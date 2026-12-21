// The Shelf, kept current on every open page: a long poll that the server
// answers as soon as anything is put on it or taken off, and the actions every
// Shelf item offers (open, copy, save as a note, remove).

import { api, inDesktopApp, isUnreachable, ApiError, type ShelfInput, type ShelfItem } from './api';
import { invoke } from './desktop';
import { capture, shelve } from './queue';
import { changed, fail, toast } from './state.svelte';

export const shelf = $state<{ items: ShelfItem[]; loaded: boolean; offline: boolean; error: string | null }>({
  items: [],
  loaded: false,
  offline: false,
  error: null,
});

/** How long the server may hold each request; it answers early on any change. */
const WAIT_S = 50;

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Keep `shelf` current until the returned function is called. */
export function watchShelf(): () => void {
  let stopped = false;
  void (async () => {
    let rev: number | undefined;
    let retry = 2_000;
    while (!stopped) {
      try {
        const answer = await api.shelf(rev, rev === undefined ? 0 : WAIT_S);
        if (stopped) break;
        if (answer) {
          rev = answer.rev;
          shelf.items = answer.items;
        }
        shelf.loaded = true;
        shelf.offline = false;
        shelf.error = null;
        retry = 2_000;
      } catch (e) {
        if (stopped) break;
        if (e instanceof ApiError && e.status === 401) break; // signed out
        shelf.offline = isUnreachable(e);
        shelf.error = e instanceof ApiError ? e.message : null;
        await sleep(retry);
        retry = Math.min(retry * 2, 60_000);
      }
    }
  })();
  return () => {
    stopped = true;
  };
}

/** What to show for an item: its title, else its link or first line of text. */
export function label(item: ShelfItem): string {
  return item.title || item.url || item.text.split('\n')[0];
}

export function domain(url: string | null): string | null {
  if (!url) return null;
  try {
    return new URL(url).hostname.replace(/^www\./, '');
  } catch {
    return null;
  }
}

/** Shared links often arrive as "Title https://…": split the link out. */
export function splitLink(text: string): ShelfInput {
  const t = text.trim();
  const m = t.match(/https?:\/\/\S+/);
  if (!m) return { text: t };
  const rest = (t.slice(0, m.index) + t.slice(m.index! + m[0].length)).trim();
  const oneLine = rest !== '' && !rest.includes('\n') && rest.length <= 300;
  return { url: m[0], title: oneLine ? rest : undefined, text: rest && !oneLine ? rest : undefined };
}

/** Put something on the Shelf. Returns whether it got there (or is queued). */
export async function put(item: ShelfInput): Promise<boolean> {
  try {
    const result = await shelve(item);
    if (result === 'queued') {
      toast('Kept on this device. It goes on the Shelf when the server answers.');
    } else {
      // Show it at once; the long poll brings the same list a moment later.
      if (!shelf.items.some((i) => i.id === result.id)) shelf.items = [result, ...shelf.items];
      toast('On the Shelf');
    }
    return true;
  } catch (e) {
    fail(e);
    return false;
  }
}

export function open(item: ShelfItem) {
  if (!item.url) return;
  if (inDesktopApp) void invoke('open_link', { url: item.url }).catch(fail);
  else window.open(item.url, '_blank', 'noopener');
}

export async function copy(item: ShelfItem) {
  const text = item.url ?? item.text;
  try {
    if (inDesktopApp) await invoke('copy_text', { text });
    else await navigator.clipboard.writeText(text);
    toast(item.url ? 'Link copied' : 'Copied');
  } catch (e) {
    fail(e);
  }
}

/** Keep it as a note in the Inbox, and take it off the Shelf. */
export async function saveAsNote(item: ShelfItem) {
  try {
    const result = await capture({
      body: item.text || item.url || '',
      title: item.title ?? undefined,
      url: item.url ?? undefined,
      kind: item.url ? 'snippet' : 'note',
    });
    await remove(item, false);
    changed();
    toast(result === 'queued' ? 'Saved on this device; it goes to the Inbox when the server answers.' : 'Saved to Inbox');
  } catch (e) {
    fail(e);
  }
}

/** Take it off the Shelf, with Undo (which puts it back). */
export async function remove(item: ShelfItem, undo = true) {
  const before = shelf.items;
  shelf.items = before.filter((i) => i.id !== item.id);
  try {
    await api.unshelve(item.id);
  } catch (e) {
    shelf.items = before;
    throw e;
  }
  if (undo) {
    toast(`Removed: ${label(item)}`, {
      action: {
        label: 'Undo',
        run: () =>
          void api
            .shelve({ url: item.url ?? undefined, title: item.title ?? undefined, text: item.text || undefined })
            .catch(fail),
      },
    });
  }
}
