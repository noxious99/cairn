// This device's copy of your notes, in IndexedDB. One database per account.
//
//   notes, points   what the server last said
//   outbox          changes made here that the server hasn't confirmed, in order
//   clashes         our text of notes that were also changed somewhere else
//   meta            how far we've synced, topic groups, and who to send as
//
// Everything that belongs together is written in one transaction, so a crash or a
// closed tab leaves either all of it or none.

import { join } from '../core/cairn_web';

/** A change as the core makes it (crates/cairn-core/src/changes.rs). */
export type Change = { id: string; at: string; op: string; note_id?: string; point_id?: string } & Record<string, unknown>;

export type Delta = {
  seq: number;
  rev: number;
  full: boolean;
  notes: { meta: { id: string }; seq: number }[];
  points: { id: string; seq: number }[];
  gone: string[];
  groups: unknown[];
};

export type ChangeResult = { id: string; outcome: 'done' | 'clash' | 'gone' | 'refused'; message?: string };

/** What to store (crates/cairn-core/src/library.rs). */
export type Writes = {
  changes?: Change[];
  done?: string[];
  failed?: ChangeResult[];
  clashes?: { id: string; mine: string }[];
  settled?: string[];
  delta?: Delta;
};

/** An outbox row. Once `sent`, its contents never change: the server may have them. */
export type Waiting = { n: number; change: Change; sent?: boolean; error?: string };

export type Account = { server: string; token: string };

const STORES = ['notes', 'points', 'outbox', 'clashes', 'meta'];

const ask = <T>(request: IDBRequest<T>): Promise<T> =>
  new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });

const finished = (tx: IDBTransaction): Promise<void> =>
  new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve();
    tx.onabort = () => reject(tx.error ?? new Error("couldn't save on this device"));
  });

export const dbName = (user: string) => `cairn-${user}`;

export class LocalDb {
  private constructor(private db: IDBDatabase) {
    // Signing out in another window deletes the database; don't stand in the way.
    db.onversionchange = () => db.close();
  }

  static async open(user: string): Promise<LocalDb> {
    const request = indexedDB.open(dbName(user), 1);
    request.onupgradeneeded = () => {
      const db = request.result;
      db.createObjectStore('notes', { keyPath: 'meta.id' });
      db.createObjectStore('points', { keyPath: 'id' });
      const outbox = db.createObjectStore('outbox', { keyPath: 'n', autoIncrement: true });
      outbox.createIndex('id', 'change.id', { unique: true });
      outbox.createIndex('note', 'change.note_id');
      db.createObjectStore('clashes', { keyPath: 'id' });
      db.createObjectStore('meta');
    };
    return new LocalDb(await ask(request));
  }

  static async remove(user: string): Promise<void> {
    const request = indexedDB.deleteDatabase(dbName(user));
    await ask(request);
  }

  close() {
    this.db.close();
  }

  /** Everything, in the shape the core loads. `synced`: whether the server has ever answered. */
  async load() {
    const tx = this.db.transaction(STORES);
    const all = (name: string) => ask(tx.objectStore(name).getAll());
    const meta = (key: string) => ask(tx.objectStore('meta').get(key));
    const [notes, points, outbox, clashes, seq, groups] = await Promise.all([
      all('notes'),
      all('points'),
      all('outbox') as Promise<Waiting[]>,
      all('clashes'),
      meta('seq'),
      meta('groups'),
    ]);
    return {
      synced: seq !== undefined,
      stored: { seq: seq ?? 0, notes, points, clashes, groups: groups ?? [], changes: outbox.map((w) => w.change) },
    };
  }

  /**
   * Store writes, all or nothing. Returns them as stored: typing that carries on
   * from an edit not sent yet is folded into that edit.
   */
  async write(w: Writes): Promise<Writes> {
    const tx = this.db.transaction(STORES, 'readwrite');
    const done = finished(tx);
    // A failed step aborts the transaction, which `done` reports.
    done.catch(() => {});
    const store = (name: string) => tx.objectStore(name);
    const outbox = store('outbox');
    const row = (id: string) => ask<Waiting | undefined>(outbox.index('id').get(id));
    try {
      const changes: Change[] = [];
      for (const change of w.changes ?? []) {
        const same = await row(change.id);
        if (same) {
          outbox.put({ ...same, change });
          changes.push(change);
          continue;
        }
        const last =
          change.op === 'note_edit'
            ? (await ask(outbox.index('note').openCursor(IDBKeyRange.only(change.note_id!), 'prev')))?.value as Waiting | undefined
            : undefined;
        const joined = last && !last.sent && !last.error ? join(JSON.stringify(last.change), JSON.stringify(change)) : undefined;
        if (last && joined) {
          const merged = JSON.parse(joined) as Change;
          outbox.put({ ...last, change: merged });
          changes.push(merged);
        } else {
          outbox.add({ change });
          changes.push(change);
        }
      }
      for (const id of w.done ?? []) {
        const r = await row(id);
        if (r) outbox.delete(r.n);
      }
      for (const f of w.failed ?? []) {
        const r = await row(f.id);
        if (r) outbox.put({ ...r, error: f.message ?? 'the server refused it' });
      }
      for (const c of w.clashes ?? []) store('clashes').put(c);
      for (const id of w.settled ?? []) store('clashes').delete(id);
      let delta = w.delta;
      if (delta) {
        const seq = await ask<number | undefined>(store('meta').get('seq'));
        if (!delta.full && seq !== undefined && delta.seq < seq) delta = undefined;
      }
      if (delta) {
        if (delta.full) {
          store('notes').clear();
          store('points').clear();
        }
        for (const id of delta.gone) {
          store('notes').delete(id);
          store('points').delete(id);
        }
        for (const n of delta.notes) store('notes').put(n);
        for (const p of delta.points) store('points').put(p);
        store('meta').put(delta.seq, 'seq');
        store('meta').put(delta.groups, 'groups');
      }
      await done;
      return { ...w, changes, delta };
    } catch (e) {
      try {
        tx.abort();
      } catch {
        /* already over */
      }
      throw e;
    }
  }

  /** The next changes to send, marked as sent. */
  async take(max: number, maxBytes: number): Promise<Change[]> {
    const tx = this.db.transaction('outbox', 'readwrite');
    const outbox = tx.objectStore('outbox');
    const out: Change[] = [];
    let bytes = 0;
    for (const r of (await ask(outbox.getAll())) as Waiting[]) {
      if (r.error) continue;
      bytes += JSON.stringify(r.change).length;
      if (out.length && (out.length >= max || bytes > maxBytes)) break;
      if (!r.sent) outbox.put({ ...r, sent: true });
      out.push(r.change);
    }
    await finished(tx);
    return out;
  }

  /** Changes not confirmed yet, and those the server refused. */
  async outbox(): Promise<{ waiting: number; refused: Waiting[] }> {
    const rows = (await ask(this.db.transaction('outbox').objectStore('outbox').getAll())) as Waiting[];
    const refused = rows.filter((r) => r.error);
    return { waiting: rows.length - refused.length, refused };
  }

  /** Give refused changes another chance. */
  async retry(): Promise<void> {
    const tx = this.db.transaction('outbox', 'readwrite');
    const outbox = tx.objectStore('outbox');
    for (const r of (await ask(outbox.getAll())) as Waiting[]) if (r.error) outbox.put({ ...r, error: undefined });
    await finished(tx);
  }

  /** Who the service worker sends as when no window is open. */
  async setAccount(account: Account): Promise<void> {
    const tx = this.db.transaction('meta', 'readwrite');
    tx.objectStore('meta').put(account, 'account');
    await finished(tx);
  }
}
