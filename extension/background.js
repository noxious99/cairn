// Right-click menu and the Alt+Shift+S shortcut: save straight away, show ✓ or ! on the icon.
// "Put on Shelf" sends a link or page to the Shelf, to pick up on another device.
import { call, noteFrom, selectionIn } from './cairn.js';

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({ id: 'selection', title: 'Save selection to Cairn', contexts: ['selection'] });
  chrome.contextMenus.create({ id: 'link', title: 'Save link to Cairn', contexts: ['link'] });
  chrome.contextMenus.create({ id: 'page', title: 'Save page to Cairn', contexts: ['page'] });
  chrome.contextMenus.create({ id: 'shelf-link', title: 'Put link on Cairn Shelf', contexts: ['link'] });
  chrome.contextMenus.create({ id: 'shelf-page', title: 'Put page on Cairn Shelf', contexts: ['page'] });
});

async function flash(tabId, ok, message) {
  await chrome.action.setBadgeBackgroundColor({ color: ok ? '#2e7d4f' : '#c23b2a', tabId });
  await chrome.action.setBadgeText({ text: ok ? '✓' : '!', tabId });
  await chrome.action.setTitle({ title: message, tabId });
  setTimeout(() => {
    chrome.action.setBadgeText({ text: '', tabId });
    chrome.action.setTitle({ title: 'Save to Cairn', tabId });
  }, ok ? 2500 : 8000);
}

async function save(tab, note) {
  try {
    const saved = await call('POST', '/api/notes', note);
    await flash(tab.id, true, `Saved: ${saved.meta.title}`);
  } catch (e) {
    await flash(tab.id, false, e.message);
  }
}

async function shelve(tab, item) {
  try {
    await call('POST', '/api/shelf', item);
    await flash(tab.id, true, 'On the Shelf');
  } catch (e) {
    await flash(tab.id, false, e.message);
  }
}

chrome.contextMenus.onClicked.addListener((info, tab) => {
  if (!tab) return;
  if (info.menuItemId === 'shelf-link') {
    void shelve(tab, { url: info.linkUrl, title: info.linkText || undefined });
  } else if (info.menuItemId === 'shelf-page') {
    void shelve(tab, { url: tab.url, title: tab.title });
  } else if (info.menuItemId === 'selection') {
    void save(tab, noteFrom({ text: info.selectionText, url: tab.url, title: tab.title }));
  } else if (info.menuItemId === 'link') {
    void save(tab, noteFrom({ text: '', url: info.linkUrl, title: info.linkUrl, kind: 'snippet' }));
  } else {
    void save(tab, noteFrom({ text: '', url: tab.url, title: tab.title }));
  }
});

chrome.commands.onCommand.addListener(async (command, tab) => {
  if (command !== 'save-selection' || !tab) return;
  const text = await selectionIn(tab.id);
  await save(tab, noteFrom({ text, url: tab.url, title: tab.title }));
});
