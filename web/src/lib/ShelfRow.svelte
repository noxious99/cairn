<script lang="ts">
  // One thing on the Shelf: a link (click to open) or some text, with Open,
  // Copy, Save as note and Remove.
  import type { ShelfItem } from './api';
  import { age } from './format';
  import Icon from './Icon.svelte';
  import { copy, domain, label, open, remove, saveAsNote } from './shelf.svelte';
  import { fail } from './state.svelte';
  import { tip } from './tip';

  let { item, onacted }: { item: ShelfItem; /** Called after any action. */ onacted?: () => void } = $props();

  const site = $derived(domain(item.url));
  const done = (f: () => unknown) => () => {
    void Promise.resolve(f()).catch(fail);
    onacted?.();
  };
</script>

<li class="item" class:text={!item.url}>
  <span class="kind" aria-hidden="true"><Icon name={item.url ? 'link' : 'text'} /></span>
  <div class="what">
    {#if item.url}
      <a class="title" href={item.url} target="_blank" rel="noopener noreferrer" onclick={(e) => (e.preventDefault(), done(() => open(item))())}>
        {label(item)}
      </a>
    {:else}
      <p class="body">{item.text}</p>
    {/if}
    <p class="meta small muted">
      {#if site}<span>{site}</span>{/if}
      <span>{item.mine ? 'from this device' : `from ${item.from ?? 'another device'}`}</span>
      <span>{age(item.created)}</span>
    </p>
  </div>
  <div class="acts">
    {#if item.url}
      <button class="btn primary" onclick={done(() => open(item))}><Icon name="external" size="0.95rem" />Open</button>
    {/if}
    <button class="icon-btn" use:tip={{ label: item.url ? 'Copy link' : 'Copy' }} onclick={done(() => copy(item))}>
      <Icon name="copy" />
    </button>
    <button class="icon-btn" use:tip={{ label: 'Save as note' }} onclick={done(() => saveAsNote(item))}>
      <Icon name="keep" />
    </button>
    <button class="icon-btn" use:tip={{ label: 'Remove from Shelf' }} onclick={done(() => remove(item))}>
      <Icon name="close" />
    </button>
  </div>
</li>

<style>
  .item {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.75rem;
    padding: 0.7rem 0.75rem;
    border-bottom: 1px solid var(--rule);
  }
  .kind {
    color: var(--muted);
    align-self: start;
    padding-top: 0.15rem;
  }
  .title {
    display: block;
    font-weight: 700;
    color: var(--ink);
    text-decoration: none;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title:hover {
    text-decoration: underline;
  }
  .body {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .meta {
    margin: 0.15rem 0 0;
    display: flex;
    flex-wrap: wrap;
    gap: 0 0.6rem;
  }
  .acts {
    display: flex;
    align-items: center;
    gap: 0.15rem;
  }
  .acts .btn {
    margin-right: 0.25rem;
  }
  @media (max-width: 640px) {
    .item {
      grid-template-columns: auto minmax(0, 1fr);
    }
    .acts {
      grid-column: 2;
    }
  }
</style>
