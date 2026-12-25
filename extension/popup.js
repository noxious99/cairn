import { call, noteFrom, pointFrom, saveSettings, selectionIn, settings } from './cairn.js';
import { save, sendWaiting, waiting } from './outbox.js';

const $ = (id) => document.getElementById(id);
const say = (text, error = false) => {
  $('msg').textContent = text;
  $('msg').className = error ? 'msg error' : 'msg';
};

let step = 'name'; // name → password (existing account) or create (new account)
let tab;
let selected = '';

async function showSave(s) {
  $('signin').hidden = true;
  $('save').hidden = false;
  $('who').textContent = s.username;
  [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  $('from').textContent = tab?.title ? `From ${tab.title}` : '';
  selected = tab ? await selectionIn(tab.id) : '';
  $('text').value = selected;
  $('text').focus();
  await sendWaiting();
  const left = (await waiting()).length;
  if (left) say(`${left} saved here, not sent yet. The server isn't answering.`);
}

function showSignIn(s) {
  $('save').hidden = true;
  $('signin').hidden = false;
  $('server').value = s.server;
  $('username').value = s.username;
  (s.server ? $('username') : $('server')).focus();
}

$('signin-form').addEventListener('submit', async (e) => {
  e.preventDefault();
  const server = $('server').value.trim().replace(/\/$/, '');
  const username = $('username').value.trim().toLowerCase();
  say('');
  try {
    if (step === 'name') {
      const status = await call('POST', '/api/auth/check', { username }, server, '');
      if (!status.valid) return say('Usernames are 3 to 32 characters: letters, numbers, dots, dashes or underscores.', true);
      if (status.exists) {
        step = 'password';
        $('signin-step').textContent = `Welcome back, ${username}.`;
        $('confirm-label').hidden = true;
        $('signin-button').textContent = 'Sign in';
      } else if (status.signup_open) {
        step = 'create';
        $('signin-step').textContent = `There's no account named ${username} yet. Choose a password to create it.`;
        $('confirm-label').hidden = false;
        $('signin-button').textContent = 'Create account';
      } else {
        return say(`There's no account named ${username}, and this server isn't taking new accounts.`, true);
      }
      $('signin-step').hidden = false;
      $('password-label').hidden = false;
      $('password').focus();
      return;
    }
    const password = $('password').value;
    if (step === 'create' && password !== $('confirm').value) return say("The two passwords don't match.", true);
    const path = step === 'create' ? '/api/auth/register' : '/api/auth/login';
    const session = await call('POST', path, { username, password, device: 'browser extension' }, server, '');
    await saveSettings({ server, token: session.token, username: session.user.username });
    say('');
    await showSave(await settings());
  } catch (err) {
    say(err.message, true);
  }
});

$('username').addEventListener('input', () => {
  if (step === 'name') return;
  step = 'name';
  $('signin-step').hidden = $('password-label').hidden = $('confirm-label').hidden = true;
  $('signin-button').textContent = 'Continue';
});

$('save-form').addEventListener('submit', async (e) => {
  e.preventDefault();
  $('save-button').disabled = true;
  say('Saving…');
  try {
    const text = $('text').value;
    const from = { url: tab?.url, title: tab?.title };
    if ($('kind').value === 'point') {
      // Left as it was selected, it's a quote; anything else is your own words.
      const body = pointFrom(text === selected ? { quote: text, text: text ? '' : tab?.title, ...from } : { text, ...from });
      const p = await save('/api/points', body);
      say(!p ? "Kept in this browser. It's sent when the server answers." : p.subject ? `To study: #${p.subject}` : 'To study (no subject)');
    } else {
      const saved = await save('/api/notes', noteFrom({ text, ...from, kind: $('kind').value }));
      say(saved ? `Saved: ${saved.meta.title}` : "Kept in this browser. It's sent when the server answers.");
    }
    setTimeout(() => window.close(), 900);
  } catch (err) {
    say(err.message, true);
    $('save-button').disabled = false;
  }
});

$('text').addEventListener('keydown', (e) => {
  if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) $('save-form').requestSubmit();
});

$('signout').addEventListener('click', async () => {
  try {
    await call('POST', '/api/auth/logout', {});
  } catch {
    /* signed out here either way */
  }
  await saveSettings({ token: '' });
  step = 'name';
  showSignIn(await settings());
});

const s = await settings();
if (s.token && s.server) await showSave(s);
else showSignIn(s);
