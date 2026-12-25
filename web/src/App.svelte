<script lang="ts">
  import { savedSession, serverUrl } from './lib/api';
  import CairnLoader from './lib/CairnLoader.svelte';
  import Icon, { type IconName } from './lib/Icon.svelte';
  import Login from './lib/Login.svelte';
  import { shelf, watchShelf } from './lib/shelf.svelte';
  import Shortcuts from './lib/Shortcuts.svelte';
  import { GO, KEYS, typingIn } from './lib/shortcuts';
  import { changed, counts, fail, go, net, peek, peeked, route, selection, session } from './lib/state.svelte';
  import * as local from './lib/store';
  import { startSync } from './lib/sync';
  import { tip } from './lib/tip';
  import Toasts from './lib/Toasts.svelte';
  import { groupSlug, loadTopics, topics } from './lib/topics.svelte';
  import WakeStrip from './lib/WakeStrip.svelte';
  import Home from './views/Home.svelte';
  import Inbox from './views/Inbox.svelte';
  import NewNote from './views/NewNote.svelte';
  import NoteView from './views/NoteView.svelte';
  import Quick from './views/Quick.svelte';
  import Review from './views/Review.svelte';
  import Search from './views/Search.svelte';
  import Settings from './views/Settings.svelte';
  import Shelf from './views/Shelf.svelte';
  import ShelfCard from './views/ShelfCard.svelte';
  import Strip from './views/Strip.svelte';
  import Study from './views/Study.svelte';
  import StudyNow from './views/StudyNow.svelte';
  import Tags from './views/Tags.svelte';
  import Trash from './views/Trash.svelte';

  // ------------------------------------------------------------------- theme
  // Light or dark: the saved choice, else the system's. The button flips it.

  function savedTheme(): 'light' | 'dark' | null {
    try {
      const t = localStorage.getItem('cairn.theme');
      return t === 'light' || t === 'dark' ? t : null;
    } catch {
      return null;
    }
  }
  const startTheme = savedTheme();
  if (startTheme) document.documentElement.dataset.theme = startTheme;
  let theme = $state<'light' | 'dark'>(startTheme ?? (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'));

  function flipTheme() {
    theme = theme === 'dark' ? 'light' : 'dark';
    document.documentElement.dataset.theme = theme;
    try {
      localStorage.setItem('cairn.theme', theme);
    } catch {
      /* no storage: for this visit only */
    }
  }

  // ------------------------------------------------------------------- data

  let search = $state(route.name === 'search' ? (route.query.get('q') ?? '') : '');
  let searchBox = $state<HTMLInputElement>();
  const inShell = $derived(!['strip', 'quick', 'card'].includes(route.name));

  // Open this account's notes on this device, and keep them in step with the server.
  $effect(() => {
    const saved = session.user && savedSession();
    if (!saved) return;
    let stop: (() => void) | null = () => {};
    const outbox = () => void local.outbox.state().then((s) => ((counts.queued = s.waiting), (counts.refused = s.refused.length)));
    const off = [
      local.on('change', () => (changed(), outbox())),
      local.on('outbox', outbox),
      local.on('status', () => Object.assign(net, { offline: local.status.offline, oldServer: local.status.oldServer })),
    ];
    local.open(saved.user.id, { server: serverUrl() || location.origin, token: saved.token }).then(
      () => stop && (stop = startSync(saved.user.id)),
      fail,
    );
    return () => {
      stop?.();
      stop = null;
      off.forEach((f) => f());
    };
  });

  // The Shelf stays current while the app is open (the corner card watches its own).
  $effect(() => {
    if (!session.user || !inShell) return;
    return watchShelf();
  });

  let clashes = $state<{ id: string; title: string }[]>([]);

  // Navigation counts and the topic tree; refreshed whenever notes change.
  $effect(() => {
    void counts.version;
    if (!session.user || !inShell) return;
    local.store.stats().then((s) => Object.assign(counts, s), () => {});
    local.store.clashing().then((c) => (clashes = c), () => {});
    void loadTopics();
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
    }, 80);
    return () => clearTimeout(timer);
  });

  function submitSearch(e: SubmitEvent) {
    e.preventDefault();
    if (search.trim()) go(`#/search?q=${encodeURIComponent(search.trim())}`);
  }

  // --------------------------------------------------------------- keyboard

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
    // Ctrl+K (⌘K) jumps to search from anywhere, even from a text field.
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k' && inShell) {
      e.preventDefault();
      searchBox?.focus();
      searchBox?.select();
      return;
    }
    if (e.defaultPrevented || typingIn(e.target) || e.ctrlKey || e.metaKey || e.altKey) return;
    const handled = () => e.preventDefault();

    if (afterG) {
      afterG = false;
      clearTimeout(gTimer);
      if (GO[e.key]) return (handled(), go(GO[e.key].hash));
    }
    if (e.key === KEYS.help) return (handled(), (help = true));
    if (e.key === KEYS.search) return (handled(), searchBox?.focus());
    if (route.name === 'review' || (route.name === 'study' && route.param)) return; // these have their own keys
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

  // ------------------------------------------------------------- navigation

  type NavItem = { name: string; label: string; icon: IconName; count: () => number; strong?: boolean };
  const nav: NavItem[] = [
    { name: 'home', label: 'Home', icon: 'home', count: () => 0 },
    { name: 'inbox', label: 'Inbox', icon: 'inbox', count: () => counts.inbox, strong: true },
    { name: 'review', label: 'Review', icon: 'restore', count: () => counts.due, strong: true },
    { name: 'study', label: 'Study', icon: 'study', count: () => counts.study, strong: true },
    { name: 'shelf', label: 'Shelf', icon: 'shelf', count: () => shelf.items.length, strong: true },
    { name: 'all', label: 'All notes', icon: 'notes', count: () => counts.notes },
    { name: 'graph', label: 'Graph', icon: 'graph', count: () => 0 },
    { name: 'tags', label: 'Topics', icon: 'tag', count: () => 0 },
    { name: 'trash', label: 'Trash', icon: 'trash', count: () => counts.trash },
  ];
  // The phone's bottom bar: Home, Inbox, (new note), Shelf, Review.
  const tabsLeft = [nav[0], nav[1]];
  const tabsRight = [nav[4], nav[2]];

  const active = (name: string) => route.name === name || (name === 'all' && route.name === 'note');

  // The topic tree: groups open or closed, remembered on this device.
  function loadClosed(): string[] {
    try {
      return JSON.parse(localStorage.getItem('cairn.rail.closed') ?? '[]');
    } catch {
      return [];
    }
  }
  let closed = $state<string[]>(loadClosed());
  function toggleGroup(name: string) {
    closed = closed.includes(name) ? closed.filter((n) => n !== name) : [...closed, name];
    try {
      localStorage.setItem('cairn.rail.closed', JSON.stringify(closed));
    } catch {
      /* for this visit only */
    }
  }
  const searchingFor = $derived(route.name === 'search' ? (route.query.get('q') ?? '') : '');

  const host = $derived.by(() => {
    try {
      return new URL(serverUrl() || location.origin).host;
    } catch {
      return 'the server';
    }
  });
</script>

<svelte:window onkeydown={keydown} />

{#snippet tab(item: NavItem)}
  <a href="#/{item.name}" aria-current={active(item.name) ? 'page' : undefined}>
    <Icon name={item.icon} size="1.35rem" />
    <span>{item.label}{#if item.count()}&nbsp;<span class="count">{item.count()}</span>{/if}</span>
  </a>
{/snippet}

{#if !session.user}
  <Login />
{:else if route.name === 'strip'}
  <Strip />
{:else if route.name === 'quick'}
  <Quick />
{:else if route.name === 'card'}
  <ShelfCard />
{:else}
  <div class="shell" class:peeking={peekId}>
    <header class="top">
      <a class="wordmark" href="#/home" aria-label="Cairn, home">
        <svg viewBox="0 0 64 64" aria-hidden="true">
          <ellipse cx="32" cy="50" rx="22" ry="8" />
          <ellipse cx="30.5" cy="35" rx="16" ry="7" />
          <ellipse cx="33" cy="22" rx="10.5" ry="5.5" />
          <rect x="29" y="6" width="6" height="8" rx="1" class="blaze-mark" />
        </svg>
        <span>Cairn</span>
      </a>
      <form class="search" role="search" onsubmit={submitSearch}>
        <Icon name="search" size="1rem" />
        <input
          bind:this={searchBox}
          bind:value={search}
          type="search"
          placeholder="Search notes"
          aria-label="Search notes"
          autocomplete="off"
        />
        <kbd class="hint" aria-hidden="true">Ctrl K</kbd>
      </form>
      <a class="btn primary new" href="#/new"><Icon name="plus" size="1rem" />New note</a>
      <button class="icon-btn framed" use:tip={{ label: theme === 'dark' ? 'Light theme' : 'Dark theme' }} onclick={flipTheme}>
        <Icon name={theme === 'dark' ? 'sun' : 'moon'} />
      </button>
      <button class="icon-btn framed help" use:tip={{ label: 'Keyboard shortcuts', key: KEYS.help }} onclick={() => (help = true)}>
        <Icon name="keyboard" />
      </button>
      <a class="me" href="#/settings" title="{session.user.username}: settings" aria-label="Settings">
        {session.user.username.slice(0, 1).toUpperCase()}
      </a>
    </header>

    <nav class="rail" aria-label="Main">
      <ul class="pages">
        {#each nav as item (item.name)}
          <li>
            <a href="#/{item.name}" aria-current={active(item.name) ? 'page' : undefined}>
              <Icon name={item.icon} />
              <span class="label">{item.label}</span>
              {#if item.count()}<span class="count" class:strong={item.strong}>{item.count()}</span>{/if}
            </a>
          </li>
        {/each}
      </ul>

      {#if topics.data.groups.length || topics.data.ungrouped.length}
        <h2>Topics</h2>
        <ul class="tree">
          {#each topics.data.groups as g (groupSlug(g.name))}
            {@const open = !closed.includes(g.name)}
            <li>
              <div class="group">
                <button class="twisty" class:open aria-expanded={open} aria-label="{open ? 'Hide' : 'Show'} {g.name}" onclick={() => toggleGroup(g.name)}>
                  <Icon name="chevron" size="0.8rem" />
                </button>
                <a
                  href="#/search?q={encodeURIComponent('group:' + groupSlug(g.name))}"
                  aria-current={searchingFor === `group:${groupSlug(g.name)}` ? 'page' : undefined}
                ><span class="label">{g.name}</span><span class="count">{g.count}</span></a>
              </div>
              {#if open && g.tags.length}
                <ul>
                  {#each g.tags as t (t.tag)}
                    <li>
                      <a href="#/search?q={encodeURIComponent('tag:' + t.tag)}" aria-current={searchingFor === `tag:${t.tag}` ? 'page' : undefined}>
                        <span class="label">{t.tag}</span><span class="count">{t.count}</span>
                      </a>
                    </li>
                  {/each}
                </ul>
              {/if}
            </li>
          {/each}
          {#if topics.data.ungrouped.length}
            <li>
              <a class="loose" href="#/tags">
                <span class="label">Not in a group</span><span class="badge">{topics.data.ungrouped.length}</span>
              </a>
            </li>
          {/if}
        </ul>
      {/if}

      <div class="status small" role="status">
        {#if net.waking}
          <p class="state"><span class="spinner"></span>Waking the server</p>
          <p class="muted">Usually under a minute.</p>
        {:else if clashes.length}
          <p class="state"><span class="dot warn"></span>{clashes.length} changed in two places</p>
          <p class="muted"><a href="#/note/{clashes[0].id}">Choose: {clashes[0].title}</a></p>
        {:else if counts.refused}
          <p class="state"><span class="dot warn"></span>{counts.refused} not accepted</p>
          <p class="muted"><a href="#/settings">See what the server said</a></p>
        {:else if net.oldServer}
          <p class="state"><span class="dot warn"></span>Not syncing</p>
          <p class="muted">The server needs updating.</p>
        {:else if net.offline}
          <p class="state"><span class="dot warn"></span>Offline{counts.queued ? `, ${counts.queued} to send` : ''}</p>
          <p class="muted">Everything is saved on this device.</p>
        {:else if counts.queued}
          <p class="state"><span class="dot ok"></span>Saved here, sending</p>
          <p class="muted">Connected to {host}</p>
        {:else}
          <p class="state"><span class="dot ok"></span>Everything saved</p>
          <p class="muted">Connected to {host}</p>
        {/if}
      </div>
    </nav>

    <main class="main" class:fill={route.name === 'graph'}>
      {#if route.name !== 'graph'}<WakeStrip />{/if}
      {#key route.name + route.param}
        {#if route.name === 'home'}<Home />
        {:else if route.name === 'inbox'}<Inbox />
        {:else if route.name === 'review'}<Review />
        {:else if route.name === 'all'}<Search all />
        {:else if route.name === 'search'}<Search />
        {:else if route.name === 'note'}<NoteView id={route.param} />
        {:else if route.name === 'graph'}
          {#await import('./views/GraphView.svelte')}<CairnLoader label="Drawing the map" />{:then m}<m.default />{/await}
        {:else if route.name === 'study'}{#if route.param === 'now'}<StudyNow />{:else}<Study />{/if}
        {:else if route.name === 'tags'}<Tags />
        {:else if route.name === 'settings'}<Settings />
        {:else if route.name === 'trash'}<Trash />
        {:else if route.name === 'shelf'}<Shelf />
        {:else if route.name === 'new'}<NewNote />
        {:else}<Home />{/if}
      {/key}
    </main>

    {#if peekId}
      <aside class="peek" aria-label="Note">
        {#key peekId}<NoteView id={peekId} panel />{/key}
      </aside>
    {/if}

    <nav class="tabs" aria-label="Main">
      {#each tabsLeft as item (item.name)}{@render tab(item)}{/each}
      <a class="plus" href="#/new" aria-label="New note"><Icon name="plus" size="1.4rem" /></a>
      {#each tabsRight as item (item.name)}{@render tab(item)}{/each}
    </nav>
  </div>
{/if}

<Toasts />
<Shortcuts bind:open={help} />

<style>
  .shell {
    display: grid;
    grid-template-columns: 15rem minmax(0, 1fr);
    grid-template-rows: auto 1fr;
    grid-template-areas: 'top top' 'rail main';
    min-height: 100dvh;
  }

  /* ---------------------------------------------------------------- top bar */
  .top {
    grid-area: top;
    position: sticky;
    top: 0;
    z-index: 10;
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0.6rem 1.25rem;
    background: var(--surface);
    border-bottom: 1px solid var(--rule);
  }
  .wordmark {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    width: 13.25rem;
    flex: none;
    color: var(--ink);
    text-decoration: none;
    font-family: var(--display);
    font-weight: 700;
    font-size: 1.6rem;
    line-height: 1;
  }
  .wordmark svg {
    width: 1.9rem;
    height: 1.9rem;
  }
  .wordmark ellipse {
    fill: var(--ink);
  }
  .wordmark .blaze-mark {
    fill: var(--accent);
  }
  .search {
    flex: 1;
    max-width: 36rem;
    display: flex;
    align-items: center;
    gap: 0.6rem;
    padding: 0 0.6rem 0 0.75rem;
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    background: var(--page);
    color: var(--muted);
  }
  .search:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 25%, transparent);
  }
  .search input {
    flex: 1;
    min-width: 0;
    border: 0;
    background: transparent;
    padding: 0.5rem 0 0.4rem;
    color: var(--ink);
  }
  .search input:focus {
    outline: none;
  }
  .search .hint {
    font-size: 0.6875rem;
    color: var(--muted);
    background: transparent;
  }
  .search:focus-within .hint {
    display: none;
  }
  .new {
    margin-left: auto;
  }
  .framed {
    width: 2.25rem;
    height: 2.25rem;
    border: 1px solid var(--rule);
  }
  .me {
    flex: none;
    width: 2.2rem;
    height: 2.2rem;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: var(--raised);
    border: 1px solid var(--rule);
    color: var(--ink);
    font-weight: 700;
    text-decoration: none;
  }
  .me:hover {
    border-color: var(--muted);
  }

  /* ------------------------------------------------------------------- rail */
  .rail {
    grid-area: rail;
    position: sticky;
    top: 3.6rem;
    align-self: start;
    height: calc(100dvh - 3.6rem);
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    padding: 1rem 0.75rem;
    border-right: 1px solid var(--rule);
  }
  .rail ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 1px;
  }
  .pages a {
    display: flex;
    align-items: center;
    gap: 0.7rem;
    padding: 0.45rem 0.65rem 0.35rem;
    border-radius: var(--radius);
    color: var(--ink);
    text-decoration: none;
    font-weight: 600;
  }
  .pages a :global(.icon) {
    color: var(--muted);
  }
  .rail a:hover {
    background: color-mix(in srgb, var(--muted) 12%, transparent);
  }
  .rail a[aria-current='page'] {
    background: var(--raised);
    box-shadow: inset 3px 0 0 var(--accent);
    font-weight: 700;
  }
  .rail a[aria-current='page'] :global(.icon) {
    color: var(--ink);
  }
  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    font-family: var(--display);
    font-weight: 600;
    font-size: 1.05rem;
    line-height: 1;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .count.strong {
    color: var(--ink);
  }
  .rail h2 {
    margin: 1.4rem 0 0.35rem 0.65rem;
    font-family: var(--font);
    font-size: 0.8125rem;
    font-weight: 600;
    color: var(--muted);
  }
  .tree .group {
    display: flex;
    align-items: center;
  }
  .twisty {
    flex: none;
    width: 1.5rem;
    height: 1.75rem;
    display: grid;
    place-items: center;
    border: 0;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    border-radius: var(--radius);
  }
  .twisty :global(.icon) {
    transition: transform 120ms ease;
  }
  .twisty.open :global(.icon) {
    transform: rotate(90deg);
  }
  .tree .group a {
    flex: 1;
    min-width: 0;
    font-weight: 700;
  }
  .tree a {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.3rem 0.65rem 0.2rem 0.4rem;
    border-radius: var(--radius);
    color: var(--ink);
    text-decoration: none;
    font-size: 0.9375rem;
  }
  .tree ul a {
    padding-left: 1.9rem;
    color: color-mix(in srgb, var(--ink) 80%, var(--muted));
    font-weight: 500;
  }
  .tree .count {
    font-size: 0.95rem;
  }
  .tree .loose {
    padding-left: 1.9rem;
    color: var(--muted);
  }
  .badge {
    padding: 0.05rem 0.45rem 0;
    border-radius: 999px;
    background: color-mix(in srgb, var(--warn) 22%, transparent);
    color: var(--warn);
    font-size: 0.75rem;
    font-weight: 700;
  }
  .status {
    margin-top: auto;
    padding: 0.7rem 0.8rem 0.6rem;
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    background: var(--surface);
  }
  .status p {
    margin: 0;
  }
  .state {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    font-weight: 600;
  }
  .dot {
    width: 0.5rem;
    height: 0.5rem;
    border-radius: 50%;
  }
  .dot.ok {
    background: var(--ok);
  }
  .dot.warn {
    background: var(--warn);
  }
  .status .muted {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* ------------------------------------------------------------------- main */
  .main {
    grid-area: main;
    padding: 1.5rem 2rem 6rem;
    min-width: 0;
  }
  .main :global(.view) {
    max-width: 60rem;
  }
  .main :global(.view.wide) {
    max-width: 78rem;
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
    grid-template-columns: 15rem minmax(0, 1fr) clamp(24rem, 36vw, 38rem);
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
      grid-template-columns: 15rem minmax(0, 1fr);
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
      box-shadow: -12px 0 32px rgb(0 0 0 / 0.2);
    }
  }
  @media (max-width: 860px) {
    .help,
    .search .hint {
      display: none;
    }
    .wordmark {
      width: auto;
    }
  }

  /* ------------------------------------------------------------------ phone */
  @media (max-width: 640px) {
    .shell,
    .shell.peeking {
      grid-template-columns: 1fr;
      grid-template-areas: 'top' 'main';
    }
    .top {
      gap: 0.5rem;
      padding: 0.5rem 0.75rem;
    }
    .wordmark span,
    .new,
    .rail {
      display: none;
    }
    .peek {
      top: 0;
      width: 100%;
      z-index: 30;
      border-left: 0;
      box-shadow: none;
    }
    .main {
      padding: 1rem 1rem calc(5.5rem + env(safe-area-inset-bottom));
    }
    .tabs {
      display: grid;
      grid-template-columns: repeat(5, 1fr);
      align-items: center;
      position: fixed;
      left: 0;
      right: 0;
      bottom: 0;
      z-index: 20;
      background: var(--surface);
      border-top: 1px solid var(--rule);
      padding: 0.3rem 0.25rem calc(0.3rem + env(safe-area-inset-bottom));
    }
    .tabs a {
      display: grid;
      justify-items: center;
      gap: 0.1rem;
      padding: 0.35rem 0 0.25rem;
      color: var(--muted);
      text-decoration: none;
      font-weight: 600;
      font-size: 0.75rem;
      border-radius: var(--radius);
    }
    .tabs a[aria-current='page'] {
      color: var(--ink);
    }
    .tabs .count {
      font-size: 0.8rem;
    }
    .tabs .plus {
      justify-self: center;
      width: 3.25rem;
      height: 2.75rem;
      display: grid;
      place-items: center;
      padding: 0;
      color: var(--accent-ink);
      background: var(--accent);
      border-radius: var(--radius-lg);
    }
  }
</style>
