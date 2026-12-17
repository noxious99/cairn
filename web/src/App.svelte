<script lang="ts">
  import { api, type TagCount } from './lib/api';
  import Login from './lib/Login.svelte';
  import { onQueueChange, startFlushing } from './lib/queue';
  import Icon from './lib/Icon.svelte';
  import Shortcuts from './lib/Shortcuts.svelte';
  import { GO, KEYS, typingIn } from './lib/shortcuts';
  import { counts, go, peek, peeked, route, selection, session } from './lib/state.svelte';
  import { tip } from './lib/tip';
  import Toasts from './lib/Toasts.svelte';
  import Inbox from './views/Inbox.svelte';
  import NewNote from './views/NewNote.svelte';
  import NoteView from './views/NoteView.svelte';
  import Quick from './views/Quick.svelte';
  import Review from './views/Review.svelte';
  import Search from './views/Search.svelte';
  import Settings from './views/Settings.svelte';
  import Tags from './views/Tags.svelte';
  import Trash from './views/Trash.svelte';

  try {
    const theme = localStorage.getItem('cairn.theme');
    if (theme) document.documentElement.dataset.theme = theme;
  } catch {
    /* no storage: follow the system */
  }

  let search = $state(route.name === 'search' ? (route.query.get('q') ?? '') : '');
  let searchBox = $state<HTMLInputElement>();
  let tags = $state<TagCount[]>([]);

  $effect(() => {
    if (!session.user) return;
    startFlushing();
    return onQueueChange((n) => (counts.queued = n));
  });

  // Navigation counts and the tag list; refreshed whenever notes change.
  $effect(() => {
    void counts.version;
    if (!session.user || route.name === 'quick') return;
    api.stats().then((s) => Object.assign(counts, s), () => {});
    api.tags().then((t) => (tags = t.slice(0, 12)), () => {});
  });

  // Live search while on the search page.
  $effect(() => {
    const q = search;
    if (route.name !== 'search' && !q) return;
    const timer = setTimeout(() => {
      if (q.trim() && (route.name !== 'search' || route.query.get('q') !== q)) {
        history.replaceState(null, '', `#/search?q=${encodeURIComponent(q)}`);
        dispatchEvent(new HashChangeEvent('hashchange'));
      }
    }, 250);
    return () => clearTimeout(timer);
  });

  function submitSearch(e: SubmitEvent) {
    e.preventDefault();
    if (search.trim()) go(`#/search?q=${encodeURIComponent(search.trim())}`);
  }

  let help = $state(false);
  let afterG = false;
  let gTimer: ReturnType<typeof setTimeout> | undefined;

  const peekId = $derived(peeked());

  /** Rows in the list on screen, top to bottom. */
  const rows = () => [...document.querySelectorAll<HTMLElement>('main [data-row]')];
  const selectedRow = () =>
    selection.id ? document.querySelector<HTMLElement>(`main [data-row="${CSS.escape(selection.id)}"]`) : null;

  /** ↑/↓: move the highlight; with the panel open, the panel follows. */
  function moveSelection(step: number) {
    const list = rows();
    if (!list.length) return false;
    const at = list.findIndex((r) => r.dataset.row === (peekId ?? selection.id));
    const next = list[at < 0 ? 0 : Math.max(0, Math.min(list.length - 1, at + step))];
    selection.id = next.dataset.row!;
    next.scrollIntoView({ block: 'nearest' });
    if (peekId) peek(selection.id);
    return true;
  }

  // Sorting keys press the selected row's own buttons.
  const rowActions: Record<string, string> = {
    [KEYS.keep]: 'active',
    [KEYS.done]: 'done',
    [KEYS.archive]: 'archived',
    [KEYS.inbox]: 'inbox',
    [KEYS.trash]: 'trash',
    [KEYS.kind]: 'kind',
    [KEYS.rename]: 'rename',
  };

  function keydown(e: KeyboardEvent) {
    if (e.defaultPrevented || typingIn(e.target) || e.ctrlKey || e.metaKey || e.altKey) return;
    const handled = () => e.preventDefault();

    if (afterG) {
      afterG = false;
      clearTimeout(gTimer);
      if (GO[e.key]) return (handled(), go(GO[e.key].hash));
    }
    if (e.key === KEYS.help) return (handled(), (help = true));
    if (e.key === KEYS.search) return (handled(), searchBox?.focus());
    if (route.name === 'review') return; // Review has its own keys
    if (e.key === 'g') {
      afterG = true;
      gTimer = setTimeout(() => (afterG = false), 1200);
      return handled();
    }
    if (e.key === KEYS.newNote) return (handled(), go('#/new'));
    if (e.key === KEYS.down || e.key === KEYS.up) {
      if (moveSelection(e.key === KEYS.down ? 1 : -1)) handled();
      return;
    }
    const row = selectedRow();
    if (!row) return;
    if (e.key === KEYS.open) {
      handled();
      if (e.shiftKey) go(`#/note/${selection.id}`);
      else peek(selection.id);
    } else if (rowActions[e.key]) {
      handled();
      const next = rowActions[e.key] !== 'kind' && rowActions[e.key] !== 'rename';
      const neighbour = next ? (row.nextElementSibling ?? row.previousElementSibling) as HTMLElement | null : null;
      row.querySelector<HTMLElement>(`[data-act="${rowActions[e.key]}"]`)?.click();
      // If the row leaves the list, select the one that took its place.
      if (neighbour?.dataset.row) {
        queueMicrotask(() => {
          if (!selectedRow()) {
            selection.id = neighbour.dataset.row!;
            if (peekId) peek(selection.id);
          }
        });
      }
    }
  }

  const nav = [
    { name: 'inbox', label: 'Inbox', count: () => counts.inbox },
    { name: 'review', label: 'Review', count: () => counts.due },
    { name: 'all', label: 'All notes', count: () => counts.notes },
    { name: 'graph', label: 'Graph', count: () => 0 },
    { name: 'tags', label: 'Tags', count: () => 0 },
    { name: 'trash', label: 'Trash', count: () => counts.trash },
  ];

  const active = (name: string) => route.name === name || (name === 'all' && route.name === 'note');
</script>

<svelte:window onkeydown={keydown} />

{#if !session.user}
  <Login />
{:else if route.name === 'quick'}
  <Quick />
{:else}
  <div class="shell" class:peeking={peekId}>
    <header class="top">
      <a class="wordmark" href="#/inbox" aria-label="Cairn, inbox">
        <svg viewBox="0 0 64 64" aria-hidden="true">
          <ellipse cx="32" cy="50" rx="22" ry="8" />
          <ellipse cx="30.5" cy="35" rx="16" ry="7" />
          <ellipse cx="33" cy="22" rx="10.5" ry="5.5" />
          <rect x="29" y="6" width="6" height="8" rx="1" class="blaze-mark" />
        </svg>
        <span>Cairn</span>
      </a>
      <form class="search" role="search" onsubmit={submitSearch}>
        <input
          bind:this={searchBox}
          bind:value={search}
          type="search"
          class="field"
          placeholder="Search notes"
          aria-label="Search notes"
          autocomplete="off"
        />
        <kbd class="slash" aria-hidden="true">/</kbd>
      </form>
      <a class="btn primary new" href="#/new">New note <kbd>N</kbd></a>
      <button class="icon-btn help" use:tip={{ label: 'Keyboard shortcuts', key: KEYS.help }} onclick={() => (help = true)}>
        <Icon name="keyboard" size="1.25rem" />
      </button>
      <a class="settings-link btn quiet" href="#/settings" aria-label="Settings" title="Settings">
        {session.user.username}
      </a>
    </header>

    <nav class="rail" aria-label="Main">
      <ul>
        {#each nav as item (item.name)}
          <li>
            <a href="#/{item.name}" aria-current={active(item.name) ? 'page' : undefined}>
              <span>{item.label}</span>
              {#if item.count()}<span class="count">{item.count()}</span>{/if}
            </a>
          </li>
        {/each}
      </ul>
      {#if tags.length}
        <h2 class="small muted">Tags</h2>
        <ul class="tags">
          {#each tags as t (t.tag)}
            <li><a href="#/search?q={encodeURIComponent('#' + t.tag)}"><span>#{t.tag}</span><span class="count">{t.count}</span></a></li>
          {/each}
        </ul>
      {/if}
      {#if counts.queued}
        <p class="queued small">{counts.queued} waiting to send</p>
      {/if}
    </nav>

    <main class="main" class:fill={route.name === 'graph'}>
      {#key route.name + route.param}
        {#if route.name === 'inbox'}<Inbox />
        {:else if route.name === 'review'}<Review />
        {:else if route.name === 'all'}<Search all />
        {:else if route.name === 'search'}<Search />
        {:else if route.name === 'note'}<NoteView id={route.param} />
        {:else if route.name === 'graph'}
          {#await import('./views/GraphView.svelte') then m}<m.default />{/await}
        {:else if route.name === 'tags'}<Tags />
        {:else if route.name === 'settings'}<Settings />
        {:else if route.name === 'trash'}<Trash />
        {:else if route.name === 'new'}<NewNote />
        {:else}<Inbox />{/if}
      {/key}
    </main>

    {#if peekId}
      <aside class="peek" aria-label="Note">
        {#key peekId}<NoteView id={peekId} panel />{/key}
      </aside>
    {/if}

    <nav class="tabs" aria-label="Main">
      <a href="#/inbox" aria-current={route.name === 'inbox' ? 'page' : undefined}>Inbox{#if counts.inbox}<span class="count">{counts.inbox}</span>{/if}</a>
      <a href="#/search" aria-current={route.name === 'search' ? 'page' : undefined}>Search</a>
      <a class="plus" href="#/new" aria-label="New note">+</a>
      <a href="#/review" aria-current={route.name === 'review' ? 'page' : undefined}>Review{#if counts.due}<span class="count">{counts.due}</span>{/if}</a>
      <a href="#/graph" aria-current={route.name === 'graph' ? 'page' : undefined}>Graph</a>
    </nav>
  </div>
{/if}

<Toasts />
<Shortcuts bind:open={help} />

<style>
  .shell {
    display: grid;
    grid-template-columns: 13.5rem minmax(0, 1fr);
    grid-template-rows: auto 1fr;
    grid-template-areas: 'top top' 'rail main';
    min-height: 100dvh;
  }
  .top {
    grid-area: top;
    position: sticky;
    top: 0;
    z-index: 10;
    display: flex;
    align-items: center;
    gap: 1rem;
    padding: 0.6rem 1.25rem;
    background: var(--page);
    border-bottom: 1px solid var(--rule);
  }
  .wordmark {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    width: 11.75rem;
    flex: none;
    color: var(--ink);
    text-decoration: none;
    font-weight: 800;
    font-size: 1.25rem;
    letter-spacing: -0.02em;
  }
  .wordmark svg {
    width: 1.75rem;
    height: 1.75rem;
  }
  .wordmark ellipse {
    fill: var(--ink);
  }
  .wordmark .blaze-mark {
    fill: var(--blaze-snippet);
  }
  .search {
    flex: 1;
    max-width: 40rem;
    position: relative;
  }
  .search .field {
    padding-right: 2rem;
  }
  .slash {
    position: absolute;
    right: 0.6rem;
    top: 50%;
    transform: translateY(-50%);
    color: var(--muted);
    font-size: 0.75rem;
  }
  .search:focus-within .slash {
    display: none;
  }
  .settings-link {
    margin-left: -0.5rem;
  }
  .help {
    margin-left: auto;
  }
  .new kbd {
    font-size: 0.6875rem;
    background: transparent;
    border-color: color-mix(in srgb, var(--accent-ink) 40%, transparent);
    color: inherit;
    line-height: 1.3;
  }
  .rail {
    grid-area: rail;
    position: sticky;
    top: 3.6rem;
    align-self: start;
    max-height: calc(100dvh - 3.6rem);
    overflow-y: auto;
    padding: 1rem 0.75rem 2rem 1.25rem;
  }
  .rail ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 1px;
  }
  .rail a {
    display: flex;
    justify-content: space-between;
    gap: 0.5rem;
    padding: 0.4rem 0.6rem 0.3rem;
    border-radius: var(--radius);
    color: var(--ink);
    text-decoration: none;
    font-weight: 600;
  }
  .rail a:hover {
    background: var(--sunk);
  }
  .rail a[aria-current='page'] {
    background: var(--ink);
    color: var(--page);
  }
  .rail a[aria-current='page'] .count {
    color: inherit;
  }
  .rail h2 {
    margin: 1.5rem 0 0.35rem 0.6rem;
    font-weight: 700;
  }
  .rail .tags a {
    font-weight: 500;
    font-size: 0.9375rem;
  }
  .rail .tags a span:first-child {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .count {
    color: var(--muted);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }
  .queued {
    margin: 1.5rem 0.6rem 0;
    color: var(--muted);
  }
  .main {
    grid-area: main;
    padding: 1rem 2rem 6rem 1.5rem;
    min-width: 0;
  }
  .main :global(.view) {
    max-width: 60rem;
  }
  .main :global(.list) {
    list-style: none;
    margin: 0;
    padding: 0;
    max-width: 52rem;
    border-top: 1px solid var(--rule);
  }
  .main :global(.empty) {
    color: var(--muted);
    max-width: 34rem;
  }
  .main.fill {
    padding: 0;
  }
  .tabs {
    display: none;
  }

  /* The side panel: next to the list on wide screens, over it on narrower ones. */
  .shell.peeking {
    grid-template-columns: 13.5rem minmax(0, 1fr) clamp(24rem, 36vw, 38rem);
    grid-template-areas: 'top top top' 'rail main peek';
  }
  .peek {
    grid-area: peek;
    position: sticky;
    top: 3.6rem;
    align-self: start;
    height: calc(100dvh - 3.6rem);
    overflow-y: auto;
    overscroll-behavior: contain;
    background: var(--surface);
    border-left: 1px solid var(--rule);
  }
  .peek :global(.view) {
    max-width: none;
  }
  @media (max-width: 1100px) {
    .shell.peeking {
      grid-template-columns: 13.5rem minmax(0, 1fr);
      grid-template-areas: 'top top' 'rail main';
    }
    .peek {
      position: fixed;
      right: 0;
      bottom: 0;
      z-index: 15;
      width: min(34rem, calc(100vw - 3rem));
      height: auto;
      align-self: stretch;
      box-shadow: -12px 0 32px rgb(0 0 0 / 0.16);
    }
  }

  @media (max-width: 640px) {
    .shell {
      grid-template-columns: 1fr;
      grid-template-areas: 'top' 'main';
    }
    .top {
      gap: 0.6rem;
      padding: 0.5rem 1rem;
    }
    .wordmark {
      width: auto;
    }
    .wordmark span,
    .new,
    .slash,
    .help,
    .rail {
      display: none;
    }
    .settings-link {
      margin-left: auto;
    }
    .shell.peeking {
      grid-template-columns: 1fr;
      grid-template-areas: 'top' 'main';
    }
    .peek {
      top: 0;
      width: 100%;
      z-index: 30;
      border-left: 0;
      box-shadow: none;
    }
    .settings-link {
      padding-inline: 0.4rem;
    }
    .main {
      padding: 0.75rem 1rem calc(5rem + env(safe-area-inset-bottom));
    }
    .tabs {
      display: grid;
      grid-template-columns: repeat(5, 1fr);
      position: fixed;
      left: 0;
      right: 0;
      bottom: 0;
      z-index: 20;
      background: var(--page);
      border-top: 1px solid var(--rule);
      padding-bottom: env(safe-area-inset-bottom);
    }
    .tabs a {
      display: flex;
      align-items: center;
      justify-content: center;
      gap: 0.3rem;
      padding: 0.85rem 0 0.75rem;
      color: var(--muted);
      text-decoration: none;
      font-weight: 600;
      font-size: 0.8125rem;
    }
    .tabs a[aria-current='page'] {
      color: var(--ink);
      box-shadow: inset 0 2px 0 var(--ink);
    }
    .tabs .plus {
      font-size: 1.75rem;
      font-weight: 400;
      line-height: 1;
      color: var(--accent-ink);
      background: var(--accent);
      margin: 0.35rem 0.6rem;
      padding: 0;
      border-radius: var(--radius);
    }
    .tabs .count {
      font-size: 0.75rem;
    }
  }
</style>
