// Part of the service worker. The browser runs this when there's a connection
// again, even if Cairn has been closed since: it sends the changes waiting on this
// device. They stay in the outbox; the app sends them again next time it opens, the
// server answers "done already", and only then are they cleared.

const ask = (request) =>
  new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });

async function sendFrom(name) {
  const db = await ask(indexedDB.open(name));
  db.onversionchange = () => db.close();
  try {
    if (!db.objectStoreNames.contains('outbox')) return;
    const account = await ask(db.transaction('meta').objectStore('meta').get('account'));
    if (!account?.token) return;
    const tx = db.transaction('outbox', 'readwrite');
    const outbox = tx.objectStore('outbox');
    const waiting = (await ask(outbox.getAll())).filter((r) => !r.error).slice(0, 200);
    if (!waiting.length) return;
    // From here on their contents must not change: the server may have seen them.
    for (const r of waiting) if (!r.sent) outbox.put({ ...r, sent: true });
    const res = await fetch(account.server.replace(/\/$/, '') + '/api/changes', {
      method: 'POST',
      headers: { Authorization: `Bearer ${account.token}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({ changes: waiting.map((r) => r.change) }),
    });
    // A server that's down or waking up: failing makes the browser try again later.
    if (res.status >= 500) throw new Error(`server answered ${res.status}`);
  } finally {
    db.close();
  }
}

self.addEventListener('sync', (event) => {
  if (event.tag !== 'cairn-send') return;
  event.waitUntil(
    indexedDB
      .databases()
      .then((all) => Promise.all(all.filter((d) => d.name?.startsWith('cairn-')).map((d) => sendFrom(d.name)))),
  );
});
