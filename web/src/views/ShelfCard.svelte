<script lang="ts">
  // The desktop app's corner card: things put on the Shelf from your other
  // devices pop up here without taking focus. Acting on one, or ×, clears it
  // from the card; it stays on the Shelf either way.
  import { invoke } from '../lib/desktop';
  import { age } from '../lib/format';
  import Icon from '../lib/Icon.svelte';
  import { copy, domain, label, open, saveAsNote, shelf, watchShelf } from '../lib/shelf.svelte';
  import { fail } from '../lib/state.svelte';
  import type { ShelfItem } from '../lib/api';
  import { tick } from 'svelte';

  const KEY = 'cairn.shelf.seen';
  const MAX_CARDS = 3;

  function loadSeen(): Set<string> | null {
    try {
      const raw = localStorage.getItem(KEY);
      return raw ? new Set(JSON.parse(raw) as string[]) : null;
    } catch {
      return null;
    }
  }

  /** Items already shown here. `null` until the first answer on a new install. */
  let seen = $state<Set<string> | null>(loadSeen());

  function remember(ids: string[]) {
    // Keep only ids still on the Shelf, so the list doesn't grow forever.
    const onShelf = new Set(shelf.items.map((i) => i.id));
    const next = new Set([...(seen ?? []), ...ids].filter((id) => onShelf.has(id)));
    seen = next;
    try {
      localStorage.setItem(KEY, JSON.stringify([...next]));
    } catch {
      /* no storage: the card may show an item again after a restart */
    }
  }

  $effect(() => watchShelf());

  // On a new install, don't pop up everything already on the Shelf.
  $effect(() => {
    if (shelf.loaded && seen === null) remember(shelf.items.map((i) => i.id));
  });

  const fresh = $derived(
    seen === null ? [] : shelf.items.filter((i) => !i.mine && !seen!.has(i.id)).slice(0, MAX_CARDS),
  );
  const more = $derived(seen === null ? 0 : shelf.items.filter((i) => !i.mine && !seen!.has(i.id)).length - fresh.length);

  let card: HTMLElement | undefined = $state();

  // Show the window, sized to the cards, or hide it when there are none.
  $effect(() => {
    void fresh.length;
    void more;
    void tick().then(() => {
      if (fresh.length && card) void invoke('show_card', { height: Math.ceil(card.getBoundingClientRect().height) });
      else void invoke('hide_card');
    });
  });

  function act(item: ShelfItem, f: (i: ShelfItem) => unknown) {
    remember([item.id]);
    void Promise.resolve(f(item)).catch(fail);
  }
</script>

{#if fresh.length}
  <main class="cards" bind:this={card}>
    <header class="top small">
      <span><Icon name="shelf" size="0.95rem" />On your Shelf</span>
      <button class="icon-btn" title="Hide all (they stay on the Shelf)" aria-label="Hide all" onclick={() => remember(fresh.map((i) => i.id))}>
        <Icon name="close" size="1rem" />
      </button>
    </header>
    {#each fresh as item (item.id)}
      <article class="card">
        <p class="from small muted">From {item.from ?? 'another device'}{' · '}{age(item.created)}</p>
        {#if item.url}
          <p class="title">{label(item)}</p>
          {#if domain(item.url)}<p class="site small muted">{domain(item.url)}</p>{/if}
        {:else}
          <p class="text">{item.text}</p>
        {/if}
        <div class="acts">
          {#if item.url}
            <button class="btn primary" onclick={() => act(item, open)}><Icon name="external" size="0.95rem" />Open</button>
          {/if}
          <button class="btn" onclick={() => act(item, copy)}><Icon name="copy" size="0.95rem" />Copy</button>
          <button class="btn quiet" onclick={() => act(item, saveAsNote)}>Save as note</button>
          <button class="icon-btn dismiss" title="Dismiss (stays on the Shelf)" aria-label="Dismiss" onclick={() => remember([item.id])}>
            <Icon name="close" size="1rem" />
          </button>
        </div>
      </article>
    {/each}
    {#if more > 0}<p class="more small muted">and {more} more on the Shelf</p>{/if}
  </main>
{/if}

<style>
  :global(body:has(.cards)) {
    background: var(--surface);
    overflow: hidden;
  }
  .cards {
    display: grid;
    gap: 0.5rem;
    padding: 0.6rem 0.6rem 0.7rem;
    border-top: 3px solid var(--accent);
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-weight: 700;
  }
  .top span {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
  }
  .top .icon-btn {
    width: 1.6rem;
    height: 1.6rem;
  }
  .card {
    display: grid;
    gap: 0.2rem;
    background: var(--page);
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    padding: 0.55rem 0.65rem 0.5rem;
  }
  p {
    margin: 0;
  }
  .title {
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .text {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .acts {
    display: flex;
    align-items: center;
    gap: 0.3rem;
    margin-top: 0.35rem;
  }
  .dismiss {
    margin-left: auto;
    width: 1.75rem;
    height: 1.75rem;
  }
  .more {
    text-align: center;
  }
</style>
