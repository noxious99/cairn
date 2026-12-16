<script lang="ts">
  import { api, serverUrl } from '../lib/api';
  import { pending } from '../lib/queue';
  import { fail, session, signOut, toast } from '../lib/state.svelte';

  type Theme = 'system' | 'light' | 'dark';
  let theme = $state<Theme>((localStorage.getItem('cairn.theme') as Theme) ?? 'system');
  let current = $state('');
  let next = $state('');
  let again = $state('');
  let queued = $state(0);

  $effect(() => {
    void pending().then((n) => (queued = n));
  });

  $effect(() => {
    if (theme === 'system') {
      document.documentElement.removeAttribute('data-theme');
      localStorage.removeItem('cairn.theme');
    } else {
      document.documentElement.dataset.theme = theme;
      localStorage.setItem('cairn.theme', theme);
    }
  });

  async function changePassword(e: SubmitEvent) {
    e.preventDefault();
    if (next.length < 8) return toast('Use at least 8 characters.', { error: true });
    if (next !== again) return toast("The new passwords don't match.", { error: true });
    try {
      await api.changePassword(current, next);
      current = next = again = '';
      toast('Password changed. Other devices were signed out.');
    } catch (e) {
      fail(e);
    }
  }

  let deletePassword = $state('');
  let confirmDelete = $state(false);

  async function deleteAccount(e: SubmitEvent) {
    e.preventDefault();
    try {
      await api.deleteAccount(deletePassword);
      signOut();
    } catch (e) {
      fail(e);
    }
  }

  async function logout() {
    try {
      await api.logout();
    } catch {
      /* signed out locally either way */
    }
    signOut();
  }
</script>

<section class="view settings">
  <h1>Settings</h1>

  <div class="block">
    <h2>Account</h2>
    <p>Signed in as <strong>{session.user?.username}</strong> on {serverUrl() || location.origin}.</p>
    {#if queued}<p class="muted">{queued} note(s) saved on this device, waiting for the server.</p>{/if}
    <p><a href="#/trash">Trash</a>: deleted notes, kept for 30 days.</p>
    <button class="btn" onclick={logout}>Sign out</button>
  </div>

  <form class="block" onsubmit={changePassword}>
    <h2>Change password</h2>
    <input type="text" class="sr-only" value={session.user?.username} autocomplete="username" readonly tabindex="-1" />
    <label class="stack">Current password<input class="field" type="password" bind:value={current} autocomplete="current-password" required /></label>
    <label class="stack">New password<input class="field" type="password" bind:value={next} autocomplete="new-password" minlength="8" required /></label>
    <label class="stack">New password again<input class="field" type="password" bind:value={again} autocomplete="new-password" required /></label>
    <div><button class="btn primary">Change password</button></div>
  </form>

  <div class="block">
    <h2>Appearance</h2>
    <div class="themes" role="radiogroup" aria-label="Theme">
      {#each ['system', 'light', 'dark'] as t (t)}
        <label><input type="radio" name="theme" value={t} bind:group={theme} /> {t === 'system' ? 'Match the system' : t === 'light' ? 'Light' : 'Dark'}</label>
      {/each}
    </div>
  </div>

  <div class="block">
    <h2>Keyboard</h2>
    <dl class="keys">
      <dt><kbd>/</kbd></dt><dd>Search</dd>
      <dt><kbd>n</kbd></dt><dd>New note</dd>
      <dt><kbd>Ctrl</kbd> <kbd>Enter</kbd></dt><dd>Save the note you're writing</dd>
      <dt><kbd>d</kbd> <kbd>s</kbd> <kbd>k</kbd> <kbd>a</kbd> <kbd>x</kbd></dt><dd>In review: done, snooze, keep, archive, delete</dd>
    </dl>
  </div>

  <form class="block" onsubmit={deleteAccount}>
    <h2>Delete account</h2>
    <p class="muted">Deletes your account and every note in it, on every device. This can't be undone; <code>tn export</code> first if you want a copy.</p>
    {#if confirmDelete}
      <label class="stack">Password<input class="field" type="password" bind:value={deletePassword} autocomplete="current-password" required /></label>
      <div><button class="btn danger">Delete my account and notes</button></div>
    {:else}
      <div><button type="button" class="btn danger" onclick={() => (confirmDelete = true)}>Delete account…</button></div>
    {/if}
  </form>

  <div class="block">
    <h2>Other ways in</h2>
    <p>On Android, open this page in Chrome and choose <em>Add to home screen</em>. Cairn then shows up in the share menu of other apps.</p>
    <p>From a terminal: <code>tn login</code>, then <code>tn add "…"</code>. <code>tn export ~/cairn-backup</code> saves every note as a Markdown file.</p>
  </div>
</section>

<style>
  .settings {
    max-width: 36rem;
  }
  h1 {
    margin: 0.5rem 0 1.5rem;
  }
  .block {
    display: grid;
    gap: 0.75rem;
    padding: 1.25rem 0;
    border-top: 1px solid var(--rule);
  }
  .block p {
    margin: 0;
  }
  .themes {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1.5rem;
  }
  .keys {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.4rem 1rem;
    margin: 0;
  }
  .keys dd {
    margin: 0;
  }
</style>
