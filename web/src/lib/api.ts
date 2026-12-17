// Talking to the Cairn server. Types mirror crates/cairn-server/src/api.rs.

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

export interface Stats {
  notes: number;
  inbox: number;
  due: number;
  trash: number;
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

let onSignedOut: () => void = () => {};
export function whenSignedOut(f: () => void) {
  onSignedOut = f;
}

async function request<T>(
  method: string,
  path: string,
  body?: unknown,
  timeoutMs = 90_000,
  server = serverUrl(),
  keepalive = false,
): Promise<T> {
  const headers: Record<string, string> = {};
  const token = read(KEYS.token);
  if (token) headers.Authorization = `Bearer ${token}`;
  if (body !== undefined) headers['Content-Type'] = 'application/json';
  const res = await fetch(server.replace(/\/$/, '') + path, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(timeoutMs),
    keepalive,
  });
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
  health: (server: string) => request<{ ok: boolean }>('GET', '/api/health', undefined, 90_000, server),
  check: (server: string, username: string) =>
    request<UsernameStatus>('POST', '/api/auth/check', { username }, 90_000, server),
  register: (server: string, username: string, password: string) =>
    request<Session>('POST', '/api/auth/register', { username, password, device: deviceName() }, 90_000, server),
  login: (server: string, username: string, password: string) =>
    request<Session>('POST', '/api/auth/login', { username, password, device: deviceName() }, 90_000, server),
  logout: () => request<void>('POST', '/api/auth/logout', {}),
  changePassword: (current: string, next: string) =>
    request<void>('POST', '/api/auth/password', { current, new: next }),
  deleteAccount: (password: string) => request<void>('POST', '/api/auth/delete', { password }),

  stats: () => request<Stats>('GET', '/api/stats'),
  search: (query: string, order: 'score' | 'recent' = 'score', limit = 50) =>
    request<Hit[]>('GET', `/api/notes?q=${q(query)}&order=${order}&limit=${limit}`),
  get: (id: string) => request<NoteDto>('GET', `/api/notes/${q(id)}`),
  create: (note: NoteInput, timeoutMs?: number) => request<NoteDto>('POST', '/api/notes', note, timeoutMs),
  /** `keepalive` lets the request finish after the page has closed. */
  update: (id: string, patch: NotePatch, version?: number, keepalive = false) =>
    request<NoteDto>('PATCH', `/api/notes/${q(id)}`, { ...patch, version }, 90_000, serverUrl(), keepalive),
  /** Move to the trash. */
  trash: (id: string) => request<void>('DELETE', `/api/notes/${q(id)}`),
  trashed: () => request<Hit[]>('GET', '/api/trash'),
  /** Delete a trashed note for good. */
  purge: (id: string) => request<void>('DELETE', `/api/trash/${q(id)}`),
  emptyTrash: () => request<{ deleted: number }>('DELETE', '/api/trash'),
  restore: (id: string) => request<NoteDto>('POST', `/api/notes/${q(id)}/restore`, {}),
  opened: (id: string) => request<void>('POST', `/api/notes/${q(id)}/open`, {}),
  snooze: (id: string, days?: number) => request<NoteDto>('POST', `/api/notes/${q(id)}/snooze`, { days }),
  review: (limit = 20) => request<Hit[]>('GET', `/api/review?limit=${limit}`),
  graph: () => request<Graph>('GET', '/api/graph'),
  tags: () => request<TagCount[]>('GET', '/api/tags'),
};

function deviceName(): string {
  if (inDesktopApp) return 'Cairn desktop';
  const ua = navigator.userAgent;
  const os = /Android/.test(ua) ? 'Android' : /iPhone|iPad/.test(ua) ? 'iOS' : /Windows/.test(ua) ? 'Windows' : /Mac/.test(ua) ? 'Mac' : 'browser';
  return `web on ${os}`;
}
