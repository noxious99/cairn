// Saving a note while it's being edited.
//
// A save goes to this device and takes a few milliseconds, so there's nothing to
// wait for or retry here; lib/sync.ts gets it to the server. What needs care is
// the text being typed: it's only replaced when the note was changed from outside
// (another window or device) and nothing here is waiting to be saved.

import type { LocalNote, NoteDto, NotePatch } from './api';
import { fail } from './state.svelte';
import { store } from './store';

export type SaveState = 'saved' | 'waiting' | 'failed';

const DELAY = 400;
const MAX_WAIT = 2000;

/** Text as the core keeps it, for telling our own saves from outside changes. */
const clean = (text: string) => text.replace(/\r\n/g, '\n').replace(/^[\r\n]+/, '').trimEnd();

export class NoteSaver {
  state = $state<SaveState>('saved');

  private pending: NotePatch = {};
  private chain: Promise<unknown> = Promise.resolve();
  private timer?: ReturnType<typeof setTimeout>;
  private firstChange = 0;
  /** The text the editor's text grew out of. */
  private base: string;

  /**
   * `show` gets the note after each change; its second argument is new text for
   * the editor, when something outside changed it.
   */
  constructor(
    private id: string,
    note: NoteDto,
    private show: (n: LocalNote, text: string | null) => void,
  ) {
    this.base = note.body;
  }

  /** Changes not yet saved, newest value for each field. */
  get unsaved(): NotePatch {
    return this.pending;
  }

  get dirty(): boolean {
    return Object.keys(this.pending).length > 0;
  }

  /** Queue a change. Saves after `delay` ms of quiet, and at least every 2 s while changes keep coming. */
  change(patch: NotePatch, delay = DELAY) {
    Object.assign(this.pending, patch);
    this.state = 'waiting';
    clearTimeout(this.timer);
    const now = Date.now();
    if (!this.firstChange) this.firstChange = now;
    const wait = Math.min(delay, Math.max(0, this.firstChange + MAX_WAIT - now));
    this.timer = setTimeout(() => void this.flush(), wait);
  }

  /** Save everything queued now. */
  flush(): Promise<void> {
    clearTimeout(this.timer);
    this.firstChange = 0;
    return this.serial(() => this.save());
  }

  /** Run another change to the note (e.g. snooze) in turn with the saves. */
  run(work: () => Promise<LocalNote>): Promise<LocalNote> {
    return this.serial(async () => {
      await this.save();
      const n = await work();
      this.take(n);
      return n;
    });
  }

  /** The note may have changed outside: show it as it is now. */
  take(n: LocalNote) {
    const outside = n.body !== this.base && this.pending.body === undefined;
    if (outside) this.base = n.body;
    this.show(n, outside ? n.body : null);
  }

  /** Show the note as it is now, once saves under way are done. `null`: it's gone. */
  refresh(): Promise<LocalNote | null> {
    return this.serial(async () => {
      const n = await store.get(this.id);
      if (n) this.take(n);
      return n;
    });
  }

  private serial<T>(work: () => Promise<T>): Promise<T> {
    const next = this.chain.then(work, work);
    this.chain = next.catch(() => {});
    return next;
  }

  private async save() {
    if (!this.dirty) return;
    const patch = this.pending;
    this.pending = {};
    try {
      const n = await store.update(this.id, patch, patch.body === undefined ? undefined : this.base);
      // Typed since: it grew out of what was just saved, whatever that was merged with.
      if (patch.body !== undefined) this.base = clean(patch.body);
      this.state = this.dirty ? 'waiting' : 'saved';
      this.take(n);
    } catch (e) {
      // Put it back under anything typed since.
      this.pending = { ...patch, ...this.pending };
      this.state = 'failed';
      fail(e);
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
