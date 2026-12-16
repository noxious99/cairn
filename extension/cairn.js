// Shared by the popup and the background worker: settings and API calls.

export async function settings() {
  const s = await chrome.storage.local.get(['server', 'token', 'username']);
  return { server: s.server ?? '', token: s.token ?? '', username: s.username ?? '' };
}

export async function saveSettings(values) {
  await chrome.storage.local.set(values);
}

export async function call(method, path, body, server, token) {
  const s = await settings();
  server = (server ?? s.server).replace(/\/$/, '');
  token = token ?? s.token;
  if (!server) throw new Error('Set up Cairn first: click the Cairn button in the toolbar.');
  const headers = { 'Content-Type': 'application/json' };
  if (token) headers.Authorization = `Bearer ${token}`;
  let res;
  try {
    res = await fetch(server + path, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(90_000),
    });
  } catch {
    throw new Error(`Can't reach ${server}. If it's on a free plan it may be waking up; try again in a minute.`);
  }
  if (res.status === 204) return null;
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    if (res.status === 401 && token && data.error === 'sign in first') {
      await saveSettings({ token: '' });
      throw new Error('Your Cairn session ended. Sign in again from the toolbar button.');
    }
    throw new Error(data.error ?? res.statusText);
  }
  return data;
}

/** Turn what was selected on a page into a note. */
export function noteFrom({ text, url, title, kind }) {
  const body = (text ?? '').trim();
  return {
    body: body || url,
    title: body ? undefined : title,
    kind: kind ?? 'snippet',
    url,
    source: 'web',
    source_title: title,
  };
}

/** Read the current selection in a tab. */
export async function selectionIn(tabId) {
  try {
    const [result] = await chrome.scripting.executeScript({
      target: { tabId },
      func: () => String(window.getSelection() ?? ''),
    });
    return result?.result ?? '';
  } catch {
    return ''; // e.g. the browser's own pages
  }
}
