// Talking to the Cairn server, and the types shared with it (they mirror
// crates/cairn-core/src/model.rs, points.rs and crates/cairn-server/src/api.rs).
// Notes and points don't come from here: see lib/store.ts.

import type { Change, ChangeResult, Delta } from './db';

export type Kind = 'note' | 'snippet' | 'idea' | 'fix' | 'todo';
export type Status = 'inbox' | 'active' | 'done' | 'archived';
export type SourceType = 'manual' | 'terminal' | 'web' | 'claude' | 'phone' | 'import';

export const KINDS: Kind[] = ['note', 'snippet', 'idea', 'fix', 'todo'];
export const STATUSES: Status[] = ['inbox', 'active', 'done', 'archived'];

export interface User {
  id: string;
  username: string;
}

export interface Session {
  token: string;
  user: User;
}

export interface Hit {
  id: string;
  short_id: string;
  title: string;
  kind: Kind;
  status: Status;
  priority: number;
  tags: string[];
  created: string;
  updated: string;
  source_type: SourceType;
  source_url: string | null;
  source_domain: string | null;
  source_repo: string | null;
  resurface: string | null;
  opens: number;
  backlinks: number;
  score: number;
  snippet?: string;
  /** Set in trash listings. */
  deleted_at?: string;
}

export interface Meta {
  id: string;
  title: string;
  kind: Kind;
  status: Status;
  priority: number;
  tags?: string[];
  source: { type: SourceType; url?: string; title?: string; repo?: string; branch?: string };
  created: string;
  updated: string;
  resurface?: string;
  reviews?: number;
  imported?: string;
}

export interface NoteDto {
  id: string;
  short_id: string;
  version: number;
  meta: Meta;
  body: string;
  backlinks: { id: string; title: string }[];
  links: { target: string; id: string | null }[];
}

/** A note as shown on this device. */
export interface LocalNote extends NoteDto {
  /** Has changes the server hasn't confirmed. */
  pending: boolean;
  /** The server's text, when it was changed in the same place as ours. */
  theirs?: string;
}

export interface NoteInput {
  body: string;
  title?: string;
  kind?: Kind;
  status?: Status;
  priority?: number;
  tags?: string[];
  url?: string;
  source?: SourceType;
  source_title?: string;
}

export interface NotePatch {
  title?: string;
  body?: string;
  kind?: Kind;
  status?: Status;
  priority?: number;
  tags?: string[];
  url?: string;
}

/** Something to study later. */
export interface Point {
  id: string;
  text: string;
  /** What was highlighted when it was saved. */
  quote?: string;
  /** The topic it's studied under. */
  subject?: string;
  source?: string;
  url?: string;
  status: 'open' | 'done';
  /** Not before this day. */
  due?: string;
  reviews: number;
  /** The note with its answer. */
  note_id?: string;
  created: string;
  updated: string;
  /** One line to show for it. */
  label: string;
  /** Where it came from, without the browser's name. */
  place?: string;
  /** The same for points from the same place. */
  key?: string;
  /** To study today. */
  ready: boolean;
}

export interface PointInput {
  text: string;
  quote?: string;
  subject?: string;
  source?: string;
  url?: string;
}

export interface PointEdit {
  text?: string;
  subject?: string;
  status?: 'open' | 'done';
}

export interface Stats {
  notes: number;
  inbox: number;
  due: number;
  trash: number;
  /** Study points ready today. */
  study: number;
}

export interface TagCount {
  tag: string;
  count: number;
}

export interface GraphNode {
  id: string;
  label: string;
  kind: 'note' | 'tag' | 'site' | 'repo' | 'missing';
  note_kind?: Kind;
  status?: Status;
  priority: number;
  degree: number;
}

export interface Graph {
  nodes: GraphNode[];
  edges: { source: string; target: string; kind: 'link' | 'tag' | 'site' | 'repo' }[];
}

/** Something on the Shelf: in transit between your devices, gone after 7 days. */
export interface ShelfItem {
  id: string;
  url: string | null;
  title: string | null;
  text: string;
  /** The device it was put there from, e.g. "web on Android". */
  from: string | null;
  /** Put there from this device. */
  mine: boolean;
  created: string;
}

export interface ShelfInput {
  url?: string;
  title?: string;
  text?: string;
}

export interface Today {
  sorted: number;
  reviewed: number;
}

/** Topics (tags added as chips) in their groups. */
export interface Topics {
  groups: { name: string; count: number; tags: TagCount[] }[];
  ungrouped: { tag: string; count: number; suggest: string | null }[];
  /** #words written in notes' text that aren't topics. */
  hashtags: TagCount[];
}

export interface UsernameStatus {
  exists: boolean;
  valid: boolean;
  signup_open: boolean;
}

// ------------------------------------------------------------------ plumbing

const KEYS = { server: 'cairn.server', token: 'cairn.token', user: 'cairn.user' };

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string | null) {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    /* private mode: stays signed in for this tab only */
  }
}

/** Running inside the desktop app (its pages aren't served by the Cairn server). */
export const inDesktopApp = '__TAURI_INTERNALS__' in window;

/** Where the API lives: the page's own server, or one chosen at sign-in. */
export function serverUrl(): string {
  return read(KEYS.server) ?? (inDesktopApp ? '' : location.origin);
}

export function savedSession(): { token: string; user: User } | null {
  const token = read(KEYS.token);
  const user = read(KEYS.user);
  if (!token || !user) return null;
  try {
    return { token, user: JSON.parse(user) };
  } catch {
    return null;
  }
}

export function saveSession(s: Session | null, server?: string) {
  write(KEYS.token, s?.token ?? null);
  write(KEYS.user, s ? JSON.stringify(s.user) : null);
  if (server !== undefined) write(KEYS.server, server === location.origin ? null : server);
}

export class ApiError extends Error {
  constructor(
    message: string,
    public status: number,
  ) {
    super(message);
  }
}

/** The request never reached the server (offline, asleep, wrong address). */
export function isUnreachable(e: unknown): boolean {
  return !(e instanceof ApiError);
}

// ------------------------------------------------------------ waking server
// A request still unanswered after a few seconds usually means the server is
// asleep (Render's free plan) and starting up. Pages show that, so a wait never
// looks like a hang. Long polls are left out: they wait on purpose.

const SLOW_MS = 2_500;
let inFlight = 0;
let slowTimer: ReturnType<typeof setTimeout> | undefined;
let netListener: (waking: boolean) => void = () => {};

export function onWaking(f: (waking: boolean) => void) {
  netListener = f;
}

function started() {
  inFlight++;
  if (!slowTimer) slowTimer = setTimeout(() => netListener(true), SLOW_MS);
}

function finished(answered: boolean) {
  inFlight = Math.max(0, inFlight - 1);
  if (answered || inFlight === 0) {
    clearTimeout(slowTimer);
    slowTimer = undefined;
    if (answered) netListener(false);
  }
}

let onSignedOut: () => void = () => {};
export function whenSignedOut(f: () => void) {
  onSignedOut = f;
}

type RequestOptions = {
  timeoutMs?: number;
  server?: string;
  /** Let the request finish after the page has closed. */
  keepalive?: boolean;
  /** Show "waking the server" if the answer takes long. */
  watched?: boolean;
  signal?: AbortSignal;
};

async function request<T>(
  method: string,
  path: string,
  body?: unknown,
  { timeoutMs = 90_000, server = serverUrl(), keepalive = false, watched = true, signal }: RequestOptions = {},
): Promise<T> {
  const headers: Record<string, string> = {};
  const token = read(KEYS.token);
  if (token) headers.Authorization = `Bearer ${token}`;
  if (body !== undefined) headers['Content-Type'] = 'application/json';
  if (watched) started();
  let res: Response;
  try {
    res = await fetch(server.replace(/\/$/, '') + path, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: signal ? AbortSignal.any([signal, AbortSignal.timeout(timeoutMs)]) : AbortSignal.timeout(timeoutMs),
      keepalive,
    });
  } catch (e) {
    if (watched) finished(false);
    throw e;
  }
  if (watched) finished(true);
  if (res.status === 204) return undefined as T;
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    const message = (data as { error?: string }).error ?? res.statusText;
    if (res.status === 401 && token && message === 'sign in first') onSignedOut();
    throw new ApiError(message, res.status);
  }
  return data as T;
}

const q = encodeURIComponent;

export const api = {
  check: (server: string, username: string) =>
    request<UsernameStatus>('POST', '/api/auth/check', { username }, { server }),
  register: (server: string, username: string, password: string) =>
    request<Session>('POST', '/api/auth/register', { username, password, device: deviceName() }, { server }),
  login: (server: string, username: string, password: string) =>
    request<Session>('POST', '/api/auth/login', { username, password, device: deviceName() }, { server }),
  logout: () => request<void>('POST', '/api/auth/logout', {}, { timeoutMs: 10_000 }),
  changePassword: (current: string, next: string) =>
    request<void>('POST', '/api/auth/password', { current, new: next }),
  deleteAccount: (password: string) => request<void>('POST', '/api/auth/delete', { password }),

  /**
   * What changed after `since` (or everything). With the `rev` of the last answer
   * and `wait` seconds, the server holds the request until something does
   * (`undefined` if nothing did).
   */
  sync: (since: number | undefined, rev: number | undefined, wait: number, signal: AbortSignal, watched: boolean) => {
    const query = new URLSearchParams();
    if (since !== undefined) query.set('since', String(since));
    if (rev !== undefined) query.set('rev', String(rev));
    query.set('wait', String(wait));
    return request<Delta | undefined>('GET', `/api/sync?${query}`, undefined, { timeoutMs: (wait + 60) * 1000, signal, watched });
  },
  /** Send changes made here. Sending one again is harmless. */
  push: (changes: Change[], since: number, keepalive: boolean) =>
    request<{ results: ChangeResult[]; delta?: Delta }>('POST', '/api/changes', { since, changes }, { keepalive, watched: false }),

  /**
   * The Shelf. With the `rev` of the last answer and `wait` seconds, the server
   * holds the request until the Shelf changes (`undefined` if it didn't).
   */
  shelf: (rev?: number, wait = 0) =>
    request<{ rev: number; items: ShelfItem[] } | undefined>(
      'GET',
      rev === undefined ? '/api/shelf' : `/api/shelf?rev=${rev}&wait=${wait}`,
      undefined,
      { timeoutMs: (wait + 30) * 1000, watched: false },
    ),
  unshelve: (id: string) => request<void>('DELETE', `/api/shelf/${q(id)}`),

  /** Notes sorted and reviewed since local midnight. */
  today: () => request<Today>('GET', `/api/today?tz=${-new Date().getTimezoneOffset()}`, undefined, { watched: false }),
  createGroup: (name: string) => request<void>('POST', '/api/topics/groups', { name }),
  renameGroup: (from: string, name: string) => request<void>('PATCH', `/api/topics/groups/${q(from)}`, { name }),
  deleteGroup: (name: string) => request<void>('DELETE', `/api/topics/groups/${q(name)}`),
  orderGroups: (groups: string[]) => request<void>('PUT', '/api/topics/order', { groups }),
  /** Put a topic in a group, or none (`null`). */
  placeTopic: (tag: string, group: string | null) => request<void>('PUT', `/api/topics/tags/${q(tag)}`, { group }),
  /** Renaming to an existing topic merges the two. */
  renameTopic: (tag: string, to: string) => request<{ notes: number }>('POST', `/api/topics/tags/${q(tag)}/rename`, { to }),
  deleteTopic: (tag: string) => request<{ notes: number }>('DELETE', `/api/topics/tags/${q(tag)}`),
  /** Make a #hashtag in notes' text a topic on those notes. */
  adoptHashtag: (tag: string) => request<{ notes: number }>('POST', `/api/topics/hashtags/${q(tag)}`, {}),
};

function deviceName(): string {
  if (inDesktopApp) return 'Cairn desktop';
  const ua = navigator.userAgent;
  const os = /Android/.test(ua) ? 'Android' : /iPhone|iPad/.test(ua) ? 'iOS' : /Windows/.test(ua) ? 'Windows' : /Mac/.test(ua) ? 'Mac' : 'browser';
  return `web on ${os}`;
}
