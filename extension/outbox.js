// What's saved from the browser is kept here first, then sent. If the server is
// asleep or there's no connection, it goes out later on its own. Each thing has its
// own id, so one sent twice is saved once.
import { ApiError, call, settings } from './cairn.js';

const ABC = '0123456789ABCDEFGHJKMNPQRSTVWXYZ';

/** A ULID, as the server gives notes: 26 characters, sortable by time. */
export function newId() {
  let time = '';
  for (let t = Date.now(), i = 0; i < 10; i++, t = Math.floor(t / 32)) time = ABC[t % 32] + time;
  return time + [...crypto.getRandomValues(new Uint8Array(16))].map((b) => ABC[b % 32]).join('');
}

// Every item has its own storage key, so adding and removing never overwrite
// each other, whichever page or worker does it.
const PREFIX = 'out:';

export async function waiting() {
  const all = await chrome.storage.local.get(null);
  return Object.keys(all)
    .filter((k) => k.startsWith(PREFIX))
    .sort()
    .map((k) => all[k]);
}

const send = (item) => call('POST', item.path, item.body);
const remove = (item) => chrome.storage.local.remove(PREFIX + item.id);

/** The server looked at it and won't have it; trying again won't help. */
const refused = (e) => e instanceof ApiError && [400, 413, 422].includes(e.status);

/**
 * Save something: `make(id, now)` is what to send. Answers what the server said, or `null` if it's kept here for
 * later because the server didn't answer.
 */
export async function save(path, make) {
  const s = await settings();
  if (!s.server || !s.token) throw new Error('Sign in first: click the Cairn button in the toolbar.');
  const id = newId();
  const item = { id, path, body: make(id, new Date().toISOString()), user: s.username };
  await chrome.storage.local.set({ [PREFIX + id]: item });
  try {
    const reply = await send(item);
    await remove(item);
    return reply;
  } catch (e) {
    if (refused(e)) {
      await remove(item);
      throw e;
    }
    await chrome.alarms.create('send', { delayInMinutes: 1, periodInMinutes: 5 });
    if (e instanceof ApiError && e.status < 500) throw new Error(`Kept in this browser, not sent yet: ${e.message}`);
    return null;
  }
}

/** Send what's waiting; stop trying once there's nothing left. */
export async function sendWaiting() {
  const s = await settings();
  if (!s.token) return;
  let left = 0;
  for (const item of await waiting()) {
    // Saved by someone else who used this browser: theirs, once they're back.
    if (item.user !== s.username) continue;
    try {
      await send(item);
      await remove(item);
    } catch (e) {
      if (refused(e)) {
        await chrome.storage.local.set({ [`refused:${item.id}`]: { ...item, error: e.message } });
        await remove(item);
        continue;
      }
      left++;
      break;
    }
  }
  if (!left) await chrome.alarms.clear('send');
}
