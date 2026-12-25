// Sends changes made here and brings in changes made elsewhere, in the background.
//
// Of all the open windows and tabs, one does this at a time: whoever holds the
// lock. When it closes, the next takes over. Nothing breaks if a change is sent
// twice (the server knows its id), so the lock saves work rather than data.

import { ApiError, api } from './api';
import type { ChangeResult, Delta } from './db';
import { on, outbox, received, seq, setStatus, status } from './store';

const WAIT_S = 50;
const RETRY = [1_000, 3_000, 10_000, 30_000];
const MAX_CHANGES = 100;
const MAX_BYTES = 1_000_000;
/** Browsers let requests this small finish after the page has closed. */
const KEEPALIVE_BYTES = 50_000;

/** Wait, but not past `abort`, coming back online, or being looked at again. */
function pause(ms: number, abort: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    const done = () => {
      clearTimeout(timer);
      removeEventListener('online', done);
      document.removeEventListener('visibilitychange', seen);
      abort.removeEventListener('abort', done);
      resolve();
    };
    const seen = () => document.visibilityState === 'visible' && done();
    const timer = setTimeout(done, ms);
    addEventListener('online', done);
    document.addEventListener('visibilitychange', seen);
    abort.addEventListener('abort', done);
  });
}

/** Run `work` until aborted, waiting longer after each failure in a row. */
async function keepTrying(abort: AbortSignal, work: () => Promise<void>) {
  let failures = 0;
  while (!abort.aborted) {
    try {
      await work();
      failures = 0;
    } catch (e) {
      if (abort.aborted || (e instanceof ApiError && e.status === 401)) return; // signed out
      const old = e instanceof ApiError && e.status === 404;
      setStatus(old ? { oldServer: true } : { offline: true });
      if (!(e instanceof ApiError) || e.status < 500) console.warn('sync:', e);
      await pause(old ? 60_000 : RETRY[Math.min(failures++, RETRY.length - 1)], abort);
    }
  }
}

/** Ask what's new; the server holds the question until something is. */
function pulling(abort: AbortSignal) {
  let rev: number | undefined;
  return keepTrying(abort, async () => {
    const since = status.synced ? await seq() : undefined;
    let delta: Delta | undefined;
    try {
      delta = await api.sync(since, rev, rev === undefined ? 0 : WAIT_S, abort, !status.synced);
    } catch (e) {
      rev = undefined; // ask outright next time, not only for news
      throw e;
    }
    setStatus({ offline: false, oldServer: false });
    if (!delta) return;
    await received([], delta);
    rev = delta.rev;
  });
}

function pushing(abort: AbortSignal) {
  let wake = () => {};
  const stop = on('outbox', () => wake());
  abort.addEventListener('abort', () => (stop(), wake()));
  return keepTrying(abort, async () => {
    // Listen before looking, so nothing added in between is missed.
    const more = new Promise<void>((resolve) => (wake = resolve));
    // Without the server's copy there's nothing to put the answers on.
    const stopSynced = status.synced ? null : on('status', () => status.synced && wake());
    const changes = status.synced ? await outbox.take(MAX_CHANGES, MAX_BYTES) : [];
    if (!changes.length) {
      await more;
      stopSynced?.();
      return;
    }
    const send = (some: typeof changes) =>
      seq().then((since) => api.push(some, since, JSON.stringify(some).length < KEEPALIVE_BYTES));
    try {
      const reply = await send(changes);
      await received(reply.results, reply.delta);
    } catch (e) {
      // The request itself was refused. Find the change that did it and set it
      // aside, so it doesn't hold up the others.
      if (!(e instanceof ApiError) || ![400, 413, 422].includes(e.status)) throw e;
      for (const c of changes) {
        try {
          const reply = await send([c]);
          await received(reply.results, reply.delta);
        } catch (e) {
          if (!(e instanceof ApiError) || ![400, 413, 422].includes(e.status)) throw e;
          const refused: ChangeResult = { id: c.id, outcome: 'refused', message: e.message };
          await received([refused], undefined);
        }
      }
    }
    setStatus({ offline: false });
  });
}

/** Keep this account in sync until the returned function is called. */
export function startSync(user: string): () => void {
  const stop = new AbortController();
  navigator.locks
    .request(`cairn.sync.${user}`, { signal: stop.signal }, () => Promise.all([pulling(stop.signal), pushing(stop.signal)]))
    .catch(() => {}); // stopped while waiting for its turn
  return () => stop.abort();
}

/** Wait until everything here has been sent, at most `ms`. Returns how much hasn't. */
export async function drain(ms: number): Promise<number> {
  const until = Date.now() + ms;
  for (;;) {
    const { waiting } = await outbox.state();
    if (!waiting || Date.now() > until) return waiting;
    await new Promise((r) => setTimeout(r, 150));
  }
}
