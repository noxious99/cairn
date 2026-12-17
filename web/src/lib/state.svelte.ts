// App-wide state: who's signed in, where we are, and toasts.

import { savedSession, saveSession, whenSignedOut, type Session, type User } from './api';
import { forgetTags } from './tags';

// ------------------------------------------------------------------ session

export const session = $state<{ user: User | null }>({ user: savedSession()?.user ?? null });

export function signIn(s: Session, server: string) {
  saveSession(s, server);
  session.user = s.user;
}

export function signOut() {
  saveSession(null);
  session.user = null;
}

whenSignedOut(signOut);

// ------------------------------------------------------------------ routing
// Hash routes: #/inbox, #/review, #/all, #/search?q=, #/note/<id>, #/graph,
// #/tags, #/settings, #/new, #/quick. The Android share target arrives at /share.
// `?note=<id>` on any page opens that note in the side panel.

export type Route = { name: string; param: string; query: URLSearchParams };

function parse(): Route {
  if (location.pathname === '/share') {
    const query = new URLSearchParams(location.search);
    return { name: 'new', param: '', query };
  }
  const hash = location.hash.replace(/^#\/?/, '');
  const [path, search = ''] = hash.split('?');
  const [name = 'inbox', ...rest] = path.split('/');
  return { name: name || 'inbox', param: decodeURIComponent(rest.join('/')), query: new URLSearchParams(search) };
}

export const route = $state<Route>(parse());

/** Pages visited in this tab, so Back can tell whether there's an earlier page of ours. */
let steps = 0;

window.addEventListener('hashchange', () => {
  steps++;
  Object.assign(route, parse());
});

/** Back to the previous page, or to `fallback` when this was the first one. */
export function back(fallback = '#/all') {
  if (steps > 0) history.back();
  else go(fallback);
}

/** The note open in the side panel, if any. */
export function peeked(): string | null {
  return route.name === 'note' ? null : route.query.get('note');
}

/** This page's address with the side panel showing `id` (or closed). */
export function peekHref(id: string | null): string {
  const query = new URLSearchParams(route.query);
  if (id) query.set('note', id);
  else query.delete('note');
  const q = query.toString();
  return `#/${route.name}${route.param ? '/' + encodeURIComponent(route.param) : ''}${q ? '?' + q : ''}`;
}

/**
 * Open a note in the side panel, or close it. Opening adds one history entry,
 * so Back closes the panel; switching notes while it's open replaces that entry.
 */
export function peek(id: string | null) {
  const open = peeked() !== null;
  if (!id && open && history.state?.peek) {
    history.back();
    return;
  }
  if (id && !open) history.pushState({ peek: true }, '', peekHref(id));
  else history.replaceState(history.state, '', peekHref(id));
  steps++;
  Object.assign(route, parse());
}

/** The highlighted row in a list, moved with ↑/↓. */
export const selection = $state<{ id: string | null }>({ id: null });

export function go(hash: string) {
  if (location.pathname === '/share') {
    history.replaceState(null, '', '/' + hash);
    Object.assign(route, parse());
    return;
  }
  location.hash = hash;
}

// ------------------------------------------------------------------- toasts

export type Toast = { id: number; text: string; action?: { label: string; run: () => void }; error?: boolean };

export const toasts = $state<Toast[]>([]);
let nextToast = 1;

export function toast(text: string, opts: { action?: Toast['action']; error?: boolean } = {}) {
  const t: Toast = { id: nextToast++, text, ...opts };
  toasts.push(t);
  setTimeout(() => dismiss(t.id), opts.action ? 7000 : 3500);
}

export function dismiss(id: number) {
  const i = toasts.findIndex((t) => t.id === id);
  if (i >= 0) toasts.splice(i, 1);
}

/** Move a note to the trash, with Undo. */
export async function trashNote(id: string, title: string, api: {
  trash: (id: string) => Promise<void>;
  restore: (id: string) => Promise<unknown>;
}) {
  await api.trash(id);
  changed();
  toast(`Moved to trash: ${title}`, {
    action: { label: 'Undo', run: () => void api.restore(id).then(changed, fail) },
  });
}

export function fail(e: unknown) {
  toast(e instanceof Error ? e.message : String(e), { error: true });
}

// ---------------------------------------------------------------- counters
// Inbox / due counts shown in the navigation; refreshed after changes.

export const counts = $state({ inbox: 0, due: 0, notes: 0, trash: 0, queued: 0, version: 0 });

/** Ask views to reload their data. */
export function changed() {
  counts.version++;
  forgetTags();
}
