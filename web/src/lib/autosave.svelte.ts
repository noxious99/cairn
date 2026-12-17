// Saving a note while it's being edited.
//
// One request at a time, each carrying the version the previous reply returned,
// so changes made while a save is in flight go out next instead of racing it
// (which used to end in a 409). Replies update the note's details but never the
// text being typed: the editor only takes text from outside on load or reload.

import { ApiError, api, isUnreachable, type NoteDto, type NotePatch } from './api';
import { changed, fail } from './state.svelte';

export type SaveState = 'saved' | 'waiting' | 'saving' | 'offline' | 'conflict' | 'failed';

const DELAY = 800;
const MAX_WAIT = 4000;
const RETRY = [5_000, 15_000, 30_000];

export class NoteSaver {
  state = $state<SaveState>('saved');

  private pending: NotePatch = {};
  private chain: Promise<unknown> = Promise.resolve();
  private timer?: ReturnType<typeof setTimeout>;
  private retryTimer?: ReturnType<typeof setTimeout>;
  private firstChange = 0;
  private retries = 0;

  constructor(
    private id: string,
    private version: number,
    private onSaved: (n: NoteDto) => void,
  ) {}

  /** Changes not yet saved, newest value for each field. */
  get unsaved(): NotePatch {
    return this.pending;
  }

  get dirty(): boolean {
    return Object.keys(this.pending).length > 0;
  }

  /** Queue a change. Saves after `delay` ms of quiet, and at least every 4 s while changes keep coming. */
  change(patch: NotePatch, delay = DELAY) {
    Object.assign(this.pending, patch);
    if (this.state === 'conflict') return; // wait for Keep mine / Load theirs
    if (this.state !== 'saving') this.state = 'waiting';
    clearTimeout(this.timer);
    const now = Date.now();
    if (!this.firstChange) this.firstChange = now;
    const wait = Math.min(delay, Math.max(0, this.firstChange + MAX_WAIT - now));
    this.timer = setTimeout(() => void this.flush(), wait);
  }

  /** Send everything queued now. Resolves once it's saved, or has failed. */
  flush(): Promise<void> {
    clearTimeout(this.timer);
    clearTimeout(this.retryTimer);
    this.firstChange = 0;
    return this.serial(() => this.send(true));
  }

  /** After a conflict: save ours over whatever is on the server. */
  keepMine(): Promise<void> {
    this.state = 'waiting';
    return this.serial(() => this.send(false));
  }

  /** Start over from a freshly loaded note, dropping anything unsaved. */
  reset(version: number) {
    clearTimeout(this.timer);
    clearTimeout(this.retryTimer);
    this.pending = {};
    this.firstChange = 0;
    this.retries = 0;
    this.version = version;
    this.state = 'saved';
  }

  /** Run another change to the note (e.g. snooze) in turn with the saves. */
  run(work: () => Promise<NoteDto>): Promise<NoteDto> {
    return this.serial(async () => {
      await this.send(true);
      const n = await work();
      this.version = n.version;
      this.onSaved(n);
      changed();
      return n;
    });
  }

  /** The page is going away: send what's left without waiting for a reply. */
  leave() {
    if (!this.dirty || this.state === 'conflict') return;
    clearTimeout(this.timer);
    void api.update(this.id, this.pending, undefined, true).catch(() => {});
    this.pending = {};
  }

  private serial<T>(work: () => Promise<T>): Promise<T> {
    const next = this.chain.then(work, work);
    this.chain = next.catch(() => {});
    return next;
  }

  private async send(checkVersion: boolean) {
    if (checkVersion && this.state === 'conflict') return;
    if (!this.dirty) {
      if (this.state !== 'conflict') this.state = 'saved';
      return;
    }
    const patch = this.pending;
    this.pending = {};
    this.state = 'saving';
    try {
      const n = await api.update(this.id, patch, checkVersion ? this.version : undefined);
      this.version = n.version;
      this.retries = 0;
      this.state = this.dirty ? 'waiting' : 'saved';
      this.onSaved(n);
      changed();
    } catch (e) {
      // Put it back under anything typed since.
      this.pending = { ...patch, ...this.pending };
      if (e instanceof ApiError && e.status === 409) {
        this.state = 'conflict';
      } else if (isUnreachable(e) || (e instanceof ApiError && e.status >= 500)) {
        this.state = 'offline';
        const wait = RETRY[Math.min(this.retries++, RETRY.length - 1)];
        this.retryTimer = setTimeout(() => void this.flush(), wait);
      } else {
        this.state = 'failed';
        fail(e);
      }
    }
  }
}

/** Fields of a pending patch that show in a note's details. */
export function pendingMeta(p: NotePatch): Partial<NoteDto['meta']> {
  const m: Partial<NoteDto['meta']> = {};
  if (p.kind !== undefined) m.kind = p.kind;
  if (p.status !== undefined) m.status = p.status;
  if (p.priority !== undefined) m.priority = p.priority;
  if (p.tags !== undefined) m.tags = p.tags;
  if (p.title !== undefined && p.title.trim()) m.title = p.title.trim();
  return m;
}

/**
 * Notes open for editing right now, by id. Changes made elsewhere (a list row)
 * go through the open note's saver, so they queue behind its saves instead of
 * conflicting with them.
 */
export const openNotes = new Map<string, (patch: NotePatch) => Promise<void>>();
