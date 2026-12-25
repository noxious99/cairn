<script lang="ts">
  import { api, serverUrl } from '../lib/api';
  import type { Change, Waiting } from '../lib/db';
  import { counts, fail, session, signOut, toast } from '../lib/state.svelte';
  import { outbox } from '../lib/store';
  import { drain } from '../lib/sync';

  type Theme = 'system' | 'light' | 'dark';
  let theme = $state<Theme>((localStorage.getItem('cairn.theme') as Theme) ?? 'system');
  let current = $state('');
  let next = $state('');
  let again = $state('');
  let refused = $state<Waiting[]>([]);
  let unsent = $state(0);
  let leaving = $state(false);

  $effect(() => {
    void counts.version;
    void outbox.state().then((s) => (refused = s.refused));
  });

  const what: Record<string, string> = {
    note_add: 'New note', note_edit: 'Edit to a note', note_snooze: 'Snooze', note_trash: 'Moving a note to the trash',
    note_restore: 'Restoring a note', note_purge: 'Deleting a note', point_add: 'New study point',
    point_edit: 'Edit to a study point', point_remove: 'Deleting a study point', shelf_add: 'Something for the Shelf',
  };
  /** The words in a change, to recognise it by (and copy, before giving up on it). */
  function words(c: Change): string {
    const { note, edit, point, item } = c as Record<string, { body?: string | { text: string }; text?: string; url?: string } | undefined>;
    const b = note?.body ?? edit?.body;
    return (typeof b === 'object' ? b.text : b) ?? point?.text ?? edit?.text ?? item?.text ?? item?.url ?? '';
  }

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
      await signOut();
    } catch (e) {
      fail(e);
    }
  }

  /** Signing out deletes the copy on this device, so send what's left first. */
  async function logout(anyway = false) {
    leaving = true;
    unsent = (await drain(anyway ? 0 : 4000)) + refused.length;
    if (unsent && !anyway) return void (leaving = false);
    try {
      await api.logout();
    } catch {
      /* signed out locally either way */
    }
    await signOut();
  }
</script>

<section class="view settings">
  <h1>Settings</h1>

  <div class="block">
    <h2>Account</h2>
    <p>Signed in as <strong>{session.user?.username}</strong> on {serverUrl() || location.origin}.</p>
    <p class="muted">Your notes are kept on this device and in step with the server. Signing out deletes them from here.</p>
    {#if counts.queued}<p class="muted">{counts.queued} {counts.queued === 1 ? 'change is' : 'changes are'} waiting for the server.</p>{/if}
    {#if refused.length}
      <div class="refused">
        <p><strong>The server didn't accept {refused.length === 1 ? 'this change' : 'these changes'}.</strong></p>
        <ul>
          {#each refused as r (r.n)}
            <li>
              <span>{what[r.change.op] ?? 'A change'}: {r.error}</span>
              {#if words(r.change)}<pre>{words(r.change)}</pre>{/if}
              <button class="btn quiet danger" onclick={() => outbox.discard(r.change.id).catch(fail)}>Discard</button>
            </li>
          {/each}
        </ul>
        <button class="btn" onclick={() => outbox.retry().catch(fail)}>Try again</button>
      </div>
    {/if}
    <p><a href="#/trash">Trash</a>: deleted notes, kept for 30 days.</p>
    {#if unsent}
      <p><strong>{unsent} {unsent === 1 ? 'change has' : 'changes have'} not reached the server.</strong> Signing out now loses {unsent === 1 ? 'it' : 'them'}.</p>
      <div class="pair">
        <button class="btn" onclick={() => (unsent = 0)}>Stay signed in</button>
        <button class="btn danger" onclick={() => logout(true)}>Sign out and lose {unsent === 1 ? 'it' : 'them'}</button>
      </div>
    {:else}
      <div><button class="btn" disabled={leaving} onclick={() => logout()}>{leaving ? 'Signing out…' : 'Sign out'}</button></div>
    {/if}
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
  .pair {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  .refused {
    display: grid;
    gap: 0.5rem;
    justify-items: start;
    padding: 0.75rem 1rem;
    border-left: 3px solid var(--danger);
    background: var(--surface);
  }
  .refused ul {
    margin: 0;
    padding-left: 1.1rem;
  }
  .refused pre {
    max-height: 8rem;
    overflow: auto;
    white-space: pre-wrap;
    margin: 0.25rem 0;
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
