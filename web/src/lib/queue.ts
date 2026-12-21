// Captures that couldn't reach the server (offline, or the server is waking up)
// wait in IndexedDB and are sent as soon as it answers. Notes and Shelf items alike.

import { get, set } from 'idb-keyval';
import { api, isUnreachable, type NoteDto, type NoteInput, type ShelfInput, type ShelfItem } from './api';

const KEY = 'cairn.queue';
/** Don't make someone wait on a sleeping server to save a thought. */
const SAVE_TIMEOUT_MS = 8_000;

type Queued = { note?: NoteInput; shelf?: ShelfInput; at: number };

let listeners: ((n: number) => void)[] = [];

export function onQueueChange(f: (n: number) => void) {
  listeners.push(f);
  void pending().then(f);
  return () => {
    listeners = listeners.filter((l) => l !== f);
  };
}

async function load(): Promise<Queued[]> {
  try {
    return (await get<Queued[]>(KEY)) ?? [];
  } catch {
    return [];
  }
}

async function store(items: Queued[]) {
  await set(KEY, items);
  listeners.forEach((l) => l(items.length));
}

export async function pending(): Promise<number> {
  return (await load()).length;
}

/** Save a note, or queue it if the server can't be reached right now. */
export async function capture(note: NoteInput): Promise<NoteDto | 'queued'> {
  try {
    return await api.create(note, SAVE_TIMEOUT_MS);
  } catch (e) {
    if (!isUnreachable(e)) throw e;
    await store([...(await load()), { note, at: Date.now() }]);
    return 'queued';
  }
}

/** Put something on the Shelf, or queue it if the server can't be reached right now. */
export async function shelve(item: ShelfInput): Promise<ShelfItem | 'queued'> {
  try {
    return await api.shelve(item, SAVE_TIMEOUT_MS);
  } catch (e) {
    if (!isUnreachable(e)) throw e;
    await store([...(await load()), { shelf: item, at: Date.now() }]);
    return 'queued';
  }
}

let flushing = false;

/** Send queued items in order; stop at the first that still can't get through. */
export async function flush(): Promise<number> {
  if (flushing) return 0;
  flushing = true;
  let sent = 0;
  try {
    const items = await load();
    while (items.length) {
      try {
        const { note, shelf } = items[0];
        if (note) await api.create(note);
        else if (shelf) await api.shelve(shelf);
      } catch (e) {
        if (isUnreachable(e)) break;
        // The server refused it (e.g. empty); drop it rather than retry forever.
      }
      items.shift();
      sent++;
      await store(items);
    }
  } finally {
    flushing = false;
  }
  return sent;
}

export function startFlushing() {
  window.addEventListener('online', () => void flush());
  setInterval(() => void flush(), 30_000);
  void flush();
}
