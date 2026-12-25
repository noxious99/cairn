// Your notes and points, answered from this device.
//
// Reads come straight from the core (Rust, compiled to WebAssembly) and never wait
// for the network. A change is stored on the device, shown in every open window,
// and sent in the background by lib/sync.ts. See crates/cairn-core/src/library.rs
// for how the server's copy and changes made here are combined.

import { del, get as idbGet } from 'idb-keyval';
import init, { Core, clean_source } from '../core/cairn_web';
import type { Graph, Hit, LocalNote, NoteInput, NotePatch, Point, PointEdit, PointInput, ShelfInput, Stats, TagCount, Topics } from './api';
import { LocalDb, type Account, type ChangeResult, type Delta, type Waiting, type Writes } from './db';

type Opened = { user: string; db: LocalDb; core: Core };

/** What other windows are told. */
type News = { user: string; writes?: Writes; outbox?: true; status?: Partial<SyncStatus> };

export type SyncStatus = {
  /** The first copy has arrived (now or on an earlier visit). */
  synced: boolean;
  /** The last try didn't get through. */
  offline: boolean;
  /** The server is older than this app and can't sync. */
  oldServer: boolean;
};

let current: Promise<Opened> | null = null;
/** A promise to be settled from outside. */
function later() {
  let resolve = () => {};
  const promise = new Promise<void>((r) => (resolve = r));
  return { promise, resolve };
}
let firstCopy = later();
const channel = new BroadcastChannel('cairn');
let early: { user: string; writes: Writes[] } | null = null;

export const status: SyncStatus = { synced: false, offline: false, oldServer: false };

const listeners = { change: new Set<() => void>(), status: new Set<() => void>(), outbox: new Set<() => void>() };
type Event = keyof typeof listeners;

/** Called when notes or points change, when `status` does, or when there's something to send. */
export function on(event: Event, f: () => void): () => void {
  listeners[event].add(f);
  return () => listeners[event].delete(f);
}
const emit = (event: Event) => listeners[event].forEach((f) => f());

let changeQueued = false;
/** Several writes in a row refresh the page once. */
function changed() {
  if (changeQueued) return;
  changeQueued = true;
  queueMicrotask(() => {
    changeQueued = false;
    emit('change');
  });
}

export function setStatus(next: Partial<SyncStatus>, tell = true) {
  if (Object.entries(next).every(([k, v]) => status[k as keyof SyncStatus] === v)) return;
  Object.assign(status, next);
  if (status.synced) firstCopy.resolve();
  emit('status');
  if (tell) void current?.then(({ user }) => channel.postMessage({ user, status: next } satisfies News));
}

channel.onmessage = async (e: MessageEvent<News>) => {
  const { user, writes, status: next, outbox } = e.data;
  // Arrived while the database is being read: taken in right after.
  if (writes && early?.user === user) return void early.writes.push(writes);
  const open = await current?.catch(() => null);
  if (!open || open.user !== user) return;
  if (writes) {
    open.core.absorb(JSON.stringify(writes));
    changed();
  }
  if (next) setStatus(next, false);
  if (outbox) emit('outbox');
};

/** Open this account's copy. Safe to call again for the same account. */
export function open(user: string, account: Account): Promise<Opened> {
  const before = current;
  current = (async () => {
    const was = await before?.catch(() => null);
    if (was?.user === user) {
      await was.db.setAccount(account);
      return was;
    }
    was?.db.close();
    early = { user, writes: [] };
    try {
      const [db] = await Promise.all([LocalDb.open(user), init()]);
      const { synced, stored } = await db.load();
      const core = new Core(JSON.stringify(stored));
      for (const w of early.writes) core.absorb(JSON.stringify(w));
      await db.setAccount(account);
      if (!synced) firstCopy = later();
      Object.assign(status, { synced, offline: false, oldServer: false });
      if (synced) firstCopy.resolve();
      // Ask the browser not to clear this under disk pressure.
      void navigator.storage?.persist?.().catch(() => {});
      return { user, db, core };
    } finally {
      early = null;
    }
  })();
  void current.then(async (o) => {
    emit('status');
    changed();
    await bringOldQueue(o).catch(() => {});
    emit('outbox');
  }, () => {});
  return current;
}

/** Stop using this account's copy; with `erase`, delete it from the device. */
export async function close(erase = false) {
  const closing = current;
  current = null;
  firstCopy = later();
  Object.assign(status, { synced: false, offline: false, oldServer: false });
  const was = await closing?.catch(() => null);
  if (!was) return;
  was.db.close();
  if (erase) await LocalDb.remove(was.user);
}

function opened(): Promise<Opened> {
  return current ?? Promise.reject(new Error('sign in first'));
}

// ------------------------------------------------------------------ writing

let turn: Promise<unknown> = Promise.resolve();

/** One at a time: each change is worked out from what the one before it left. */
function inTurn<T>(work: () => Promise<T>): Promise<T> {
  const next = turn.then(work, work);
  turn = next.catch(() => {});
  return next;
}

/** Store writes, then show them here and in the other windows. */
async function commit({ user, db, core }: Opened, writes: Writes): Promise<Writes> {
  const stored = await db.write(writes);
  core.absorb(JSON.stringify(stored));
  channel.postMessage({ user, writes: stored } satisfies News);
  changed();
  return stored;
}

/** Make a change with the core, store it, and have it sent. */
function change(make: (core: Core) => string): Promise<Writes> {
  return inTurn(async () => {
    const o = await opened();
    const stored = await commit(o, JSON.parse(make(o.core)) as Writes);
    if (stored.changes?.length) {
      emit('outbox');
      channel.postMessage({ user: o.user, outbox: true } satisfies News);
      sendLater();
    }
    return stored;
  });
}

/** If the page closes before the change gets through, the service worker sends it. */
function sendLater() {
  if (!('serviceWorker' in navigator) || '__TAURI_INTERNALS__' in window) return;
  void navigator.serviceWorker.ready
    .then((r) => (r as unknown as { sync?: { register(tag: string): Promise<void> } }).sync?.register('cairn-send'))
    .catch(() => {});
}

/** Notes kept by versions before this one, which queued only new notes and Shelf items. */
async function bringOldQueue(o: Opened) {
  const KEY = 'cairn.queue';
  if (!(await idbGet(KEY))) return;
  await navigator.locks.request('cairn.old-queue', async () => {
    const items = (await idbGet<{ note?: NoteInput; shelf?: ShelfInput }[]>(KEY)) ?? [];
    for (const { note, shelf } of items) {
      if (note) await inTurn(async () => commit(o, JSON.parse(o.core.add_note(JSON.stringify(note)))));
      else if (shelf) await inTurn(async () => commit(o, JSON.parse(o.core.change(shelfOp(shelf).op))));
    }
    await del(KEY);
  });
}

function shelfOp(item: ShelfInput): { id: string; op: string } {
  const id = newId();
  return { id, op: JSON.stringify({ op: 'shelf_add', item: { id, ...item } }) };
}

/** A ULID: 26 characters, sortable by time. */
function newId(): string {
  const abc = '0123456789ABCDEFGHJKMNPQRSTVWXYZ';
  let time = '';
  for (let t = Date.now(), i = 0; i < 10; i++, t = Math.floor(t / 32)) time = abc[t % 32] + time;
  return time + [...crypto.getRandomValues(new Uint8Array(16))].map((b) => abc[b % 32]).join('');
}

// ------------------------------------------------------------------ reading

/** Ask the core, once there's something to ask about. */
async function read<T>(f: (core: Core) => string): Promise<T> {
  const { core } = await opened();
  if (!status.synced) await firstCopy.promise;
  return JSON.parse(f(core)) as T;
}

/** The note a change was about, as it is now. */
async function note(id: string): Promise<LocalNote> {
  const { core } = await opened();
  const n = JSON.parse(core.get(id)) as LocalNote | null;
  if (!n) throw new Error("that note isn't here any more");
  return n;
}

export const store = {
  stats: () => read<Stats>((c) => c.stats()),
  search: (query: string, order: 'score' | 'recent' = 'score', limit = 50) =>
    read<Hit[]>((c) => c.search(query, order === 'recent', limit)),
  /** `null` if it's in the trash or gone. */
  get: (id: string) => read<LocalNote | null>((c) => c.get(id)),
  review: (limit = 20) => read<Hit[]>((c) => c.due(limit)),
  trashed: () => read<Hit[]>((c) => c.trashed()),
  graph: () => read<Graph>((c) => c.graph()),
  tags: () => read<TagCount[]>((c) => c.tags()),
  topics: () => read<Topics>((c) => c.topics()),
  /** Notes changed here and somewhere else, waiting for a choice. */
  clashing: () => read<{ id: string; title: string }[]>((c) => c.clashing()),

  async create(input: NoteInput): Promise<LocalNote> {
    const w = await change((c) => c.add_note(JSON.stringify(input)));
    return note((w.changes![0].note as { meta: { id: string } }).meta.id);
  },
  /** `base`: the text the new text was written over, if that's not what's shown now. */
  async update(id: string, patch: NotePatch, base?: string): Promise<LocalNote> {
    await change((c) => c.edit_note(id, JSON.stringify(patch), base));
    return note(id);
  },
  async settle(id: string, keep: 'mine' | 'theirs' | 'both'): Promise<LocalNote> {
    await change((c) => c.settle(id, keep));
    return note(id);
  },
  async snooze(id: string, days?: number): Promise<LocalNote> {
    await change((c) => c.snooze(id, days));
    return note(id);
  },
  opened: (id: string) => change((c) => c.opened(id)),
  trash: (id: string) => change((c) => c.trash(id)),
  restore: (id: string) => change((c) => c.restore(id)),
  purge: (id: string) => change((c) => c.purge(id)),
  async emptyTrash(): Promise<number> {
    return (await change((c) => c.empty_trash())).changes?.length ?? 0;
  },

  points: () => read<Point[]>((c) => c.points()),
  findPoints: (query: string, limit = 20) => read<Point[]>((c) => c.find_points(query, limit)),
  /** The subject a point from here most likely has. Doesn't wait for the first copy. */
  async guessSubject(source?: string, url?: string): Promise<string | null> {
    return (await opened()).core.guess_subject(source, url) ?? null;
  },
  /** A window title as points show it, without the browser's name and unread counts. */
  place: async (title: string) => (await opened(), clean_source(title)),
  addPoint: (p: PointInput) => change((c) => c.add_point(JSON.stringify(p))),
  editPoint: (id: string, edit: PointEdit) => change((c) => c.edit_point(id, JSON.stringify(edit))),
  notYet: (id: string) => change((c) => c.not_yet(id)),
  removePoint: (id: string) => change((c) => c.remove_point(id)),
  putBack: (p: Point) => change((c) => c.put_back(JSON.stringify(p))),
  /** Write the answer as a note. Returns the note's id. */
  async answer(id: string, text: string): Promise<string> {
    const w = await change((c) => c.answer(id, text));
    return (w.changes![0].note as { meta: { id: string } }).meta.id;
  },
  refile: (id: string, subject: string, everywhere: boolean) => change((c) => c.refile(id, subject, everywhere)),
  companions: async (id: string) => (await opened()).core.companion_count(id),

  /** Put something on the Shelf. Returns the id it will have there. */
  async shelve(item: ShelfInput): Promise<string> {
    const { id, op } = shelfOp(item);
    await change((c) => c.change(op));
    return id;
  },
};

// ------------------------------------------------------------- for lib/sync.ts

export const outbox = {
  take: async (max: number, maxBytes: number) => (await opened()).db.take(max, maxBytes),
  state: async (): Promise<{ waiting: number; refused: Waiting[] }> => {
    const o = await current?.catch(() => null);
    return o ? o.db.outbox() : { waiting: 0, refused: [] };
  },
  async retry() {
    await (await opened()).db.retry();
    changed();
    emit('outbox');
  },
  /** Give up on a refused change. */
  discard: (id: string) => inTurn(async () => commit(await opened(), { done: [id] })),
};

export const seq = async () => (await opened()).core.seq();

/** Take in the server's answer. */
export function received(results: ChangeResult[], delta: Delta | undefined): Promise<void> {
  return inTurn(async () => {
    const o = await opened();
    await commit(o, JSON.parse(o.core.received(JSON.stringify({ results, delta }))));
    if (delta) setStatus({ synced: true });
  });
}
