// Right-click menu and shortcuts (Alt+Shift+S saves, Alt+Shift+D keeps it to study
// later): save straight away, show ✓ or ! on the icon, … if it's sent later.
// "Put on Shelf" sends a link or page to the Shelf, to pick up on another device.
import { noteFrom, pointFrom, selectionIn, shelfFrom } from './cairn.js';
import { save as keep, sendWaiting } from './outbox.js';

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({ id: 'selection', title: 'Save selection to Cairn', contexts: ['selection'] });
  chrome.contextMenus.create({ id: 'study', title: 'Study selection later', contexts: ['selection'] });
  chrome.contextMenus.create({ id: 'link', title: 'Save link to Cairn', contexts: ['link'] });
  chrome.contextMenus.create({ id: 'page', title: 'Save page to Cairn', contexts: ['page'] });
  chrome.contextMenus.create({ id: 'shelf-link', title: 'Put link on Cairn Shelf', contexts: ['link'] });
  chrome.contextMenus.create({ id: 'shelf-page', title: 'Put page on Cairn Shelf', contexts: ['page'] });
});

chrome.runtime.onStartup.addListener(() => void sendWaiting());
chrome.alarms.onAlarm.addListener(() => void sendWaiting());

async function flash(tabId, ok, message, mark = ok ? '✓' : '!') {
  await chrome.action.setBadgeBackgroundColor({ color: ok ? '#2e7d4f' : '#c23b2a', tabId });
  await chrome.action.setBadgeText({ text: mark, tabId });
  await chrome.action.setTitle({ title: message, tabId });
  setTimeout(() => {
    chrome.action.setBadgeText({ text: '', tabId });
    chrome.action.setTitle({ title: 'Save to Cairn', tabId });
  }, ok ? 2500 : 8000);
}

/** Save it, and say so with `done(reply)`. */
async function save(tab, path, make, done) {
  try {
    const reply = await keep(path, make);
    if (reply) await flash(tab.id, true, done(reply));
    else await flash(tab.id, true, "Kept in this browser. It's sent when the server answers.", '…');
  } catch (e) {
    await flash(tab.id, false, e.message);
  }
}

const note = (tab, n) => save(tab, '/api/notes', n, (saved) => `Saved: ${saved.meta.title}`);
const shelve = (tab, item) =>
  save(tab, '/api/changes', shelfFrom(item), ({ results: [r] }) => {
    if (r.outcome === 'refused') throw new Error(r.message);
    return 'On the Shelf';
  });
const study = (tab, quote) =>
  save(tab, '/api/points', pointFrom({ text: quote ? '' : tab.title, quote, url: tab.url, title: tab.title }), (p) =>
    p.subject ? `To study: #${p.subject}` : 'To study (no subject)',
  );

chrome.contextMenus.onClicked.addListener((info, tab) => {
  if (!tab) return;
  if (info.menuItemId === 'shelf-link') {
    void shelve(tab, { url: info.linkUrl, title: info.linkText || undefined });
  } else if (info.menuItemId === 'shelf-page') {
    void shelve(tab, { url: tab.url, title: tab.title });
  } else if (info.menuItemId === 'study') {
    void study(tab, info.selectionText);
  } else if (info.menuItemId === 'selection') {
    void note(tab, noteFrom({ text: info.selectionText, url: tab.url, title: tab.title }));
  } else if (info.menuItemId === 'link') {
    void note(tab, noteFrom({ text: '', url: info.linkUrl, title: info.linkUrl, kind: 'snippet' }));
  } else {
    void note(tab, noteFrom({ text: '', url: tab.url, title: tab.title }));
  }
});

chrome.commands.onCommand.addListener(async (command, tab) => {
  if (!tab) return;
  const text = await selectionIn(tab.id);
  if (command === 'study-selection') await study(tab, text);
  else if (command === 'save-selection') await note(tab, noteFrom({ text, url: tab.url, title: tab.title }));
});
