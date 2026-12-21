<script lang="ts">
  // Sign in: type a username. If it exists, ask for the password; if not, offer
  // to create the account with that name.
  import { ApiError, api, inDesktopApp, isUnreachable, serverUrl } from './api';
  import { signIn } from './state.svelte';

  type Step = 'name' | 'password' | 'create';

  let step = $state<Step>('name');
  let server = $state(serverUrl() || (import.meta.env.VITE_DEFAULT_SERVER as string | undefined) || '');
  let showServer = $state(inDesktopApp || !serverUrl());
  let username = $state('');
  let password = $state('');
  let confirm = $state('');
  let error = $state('');
  let busy = $state(false);
  let slow = $state(false);

  const name = $derived(username.trim().toLowerCase());

  function explain(e: unknown): string {
    if (isUnreachable(e)) {
      return `Can't reach the server at ${server || location.origin}. If it's on a free plan it may be waking up, which takes up to a minute. Try again.`;
    }
    return e instanceof ApiError ? e.message : String(e);
  }

  async function run(work: () => Promise<void>) {
    error = '';
    busy = true;
    const timer = setTimeout(() => (slow = true), 3000);
    try {
      await work();
    } catch (e) {
      error = explain(e);
    } finally {
      clearTimeout(timer);
      busy = false;
      slow = false;
    }
  }

  function target(): string {
    return server.trim().replace(/\/$/, '') || location.origin;
  }

  const next = () =>
    run(async () => {
      const status = await api.check(target(), name);
      if (!status.valid) {
        error = 'Usernames are 3 to 32 characters: letters, numbers, dots, dashes or underscores.';
      } else if (status.exists) {
        step = 'password';
      } else if (status.signup_open) {
        step = 'create';
      } else {
        error = `There's no account named ${name}, and this server isn't taking new accounts.`;
      }
    });

  const signInNow = () =>
    run(async () => {
      signIn(await api.login(target(), name, password), target());
    });

  const create = () =>
    run(async () => {
      if (password.length < 8) {
        error = 'Use at least 8 characters for the password.';
        return;
      }
      if (password !== confirm) {
        error = "The two passwords don't match.";
        return;
      }
      signIn(await api.register(target(), name, password), target());
    });

  function back() {
    step = 'name';
    password = '';
    confirm = '';
    error = '';
  }
</script>

<main class="login">
  <svg class="mark" viewBox="0 0 64 64" aria-hidden="true">
    <ellipse cx="32" cy="50" rx="22" ry="8" />
    <ellipse cx="30.5" cy="35" rx="16" ry="7" />
    <ellipse cx="33" cy="22" rx="10.5" ry="5.5" />
    <rect x="29" y="6" width="6" height="8" rx="1" class="blaze-mark" />
  </svg>
  <h1>Cairn</h1>
  <p class="lede">Take a note. Find it later.</p>

  {#if step === 'name'}
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void next();
      }}
    >
      <label class="stack">
        Username
        <!-- svelte-ignore a11y_autofocus -->
        <input class="field" bind:value={username} autocomplete="username" autocapitalize="none" spellcheck="false" autofocus required />
      </label>
      {#if showServer}
        <label class="stack">
          Server
          <input class="field" bind:value={server} type="url" placeholder="https://your-cairn.onrender.com" required={inDesktopApp} />
        </label>
      {/if}
      <button class="btn primary wide" disabled={busy || !name}>{#if busy}<span class="spinner" aria-hidden="true"></span>Checking{:else}Continue{/if}</button>
      {#if !showServer}
        <button type="button" class="btn quiet" onclick={() => (showServer = true)}>Use a different server</button>
      {/if}
    </form>
  {:else if step === 'password'}
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void signInNow();
      }}
    >
      <p>Welcome back, <strong>{name}</strong>.</p>
      <input type="text" class="sr-only" value={name} autocomplete="username" readonly tabindex="-1" />
      <label class="stack">
        Password
        <!-- svelte-ignore a11y_autofocus -->
        <input class="field" type="password" bind:value={password} autocomplete="current-password" autofocus required />
      </label>
      <button class="btn primary wide" disabled={busy || !password}>{#if busy}<span class="spinner" aria-hidden="true"></span>Signing in{:else}Sign in{/if}</button>
      <button type="button" class="btn quiet" onclick={back}>Not {name}?</button>
    </form>
  {:else}
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void create();
      }}
    >
      <p>There's no account named <strong>{name}</strong> yet. Choose a password to create it.</p>
      <input type="text" class="sr-only" value={name} autocomplete="username" readonly tabindex="-1" />
      <label class="stack">
        Password
        <!-- svelte-ignore a11y_autofocus -->
        <input class="field" type="password" bind:value={password} autocomplete="new-password" minlength="8" autofocus required />
      </label>
      <label class="stack">
        Password again
        <input class="field" type="password" bind:value={confirm} autocomplete="new-password" required />
      </label>
      <button class="btn primary wide" disabled={busy || !password}>{#if busy}<span class="spinner" aria-hidden="true"></span>Creating{:else}Create account {name}{/if}</button>
      <button type="button" class="btn quiet" onclick={back}>Use a different username</button>
    </form>
  {/if}

  {#if slow}<p class="muted small">Waking the server. It sleeps when nobody has used it for a while and takes about a minute to start.</p>{/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</main>

<style>
  .login {
    max-width: 22rem;
    margin: 0 auto;
    padding: 12vh 1rem 4rem;
    display: grid;
    gap: 0.75rem;
  }
  .mark {
    width: 3.5rem;
    height: 3.5rem;
  }
  .mark ellipse {
    fill: var(--ink);
  }
  .mark .blaze-mark {
    fill: var(--blaze-snippet);
  }
  h1 {
    font-size: 2.125rem;
    letter-spacing: -0.02em;
  }
  .lede {
    margin: -0.5rem 0 1rem;
    color: var(--muted);
  }
  form {
    display: grid;
    gap: 0.9rem;
  }
  form p {
    margin: 0;
  }
  .wide {
    justify-content: center;
    padding-block: 0.6em 0.5em;
    font-size: 1rem;
  }
  .error {
    color: var(--danger);
    margin: 0;
  }
</style>
