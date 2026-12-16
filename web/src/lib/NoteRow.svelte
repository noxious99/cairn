<script lang="ts">
  import type { Hit } from './api';
  import { age, highlight, repoName } from './format';
  import Stones from './Stones.svelte';
  import type { Snippet } from 'svelte';

  let { hit, actions, link = true }: { hit: Hit; actions?: Snippet<[Hit]>; link?: boolean } = $props();
</script>

<li class="row">
  <svelte:element this={link ? 'a' : 'div'} class="hit" href={link ? `#/note/${hit.id}` : undefined}>
    <span class="blaze {hit.kind}" title={hit.kind}></span>
    <span class="text">
      <span class="title">{hit.title}</span>
      {#if hit.snippet}
        <span class="snippet">{@html highlight(hit.snippet)}</span>
      {/if}
      <span class="meta">
        {#each hit.tags.slice(0, 4) as tag (tag)}<span>#{tag}</span>{/each}
        {#if hit.source_domain}<span>{hit.source_domain}</span>
        {:else if hit.source_repo}<span>{repoName(hit.source_repo)}</span>{/if}
        {#if hit.status !== 'inbox' && hit.status !== 'active'}<span>{hit.status}</span>{/if}
        <time datetime={hit.created}>{age(hit.created)}</time>
      </span>
    </span>
    <Stones level={hit.priority} />
  </svelte:element>
  {#if actions}
    <div class="actions">{@render actions(hit)}</div>
  {/if}
</li>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    border-bottom: 1px solid var(--rule);
  }
  .hit {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: flex-start;
    gap: 0.75rem;
    padding: 0.7rem 0.25rem 0.6rem;
    color: inherit;
    text-decoration: none;
  }
  .hit:hover .title {
    text-decoration: underline;
    text-decoration-color: var(--rule);
  }
  .blaze {
    margin-top: 0.15rem;
  }
  .text {
    flex: 1;
    min-width: 0;
    display: grid;
    gap: 0.15rem;
  }
  .title {
    font-weight: 650;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .snippet {
    color: var(--muted);
    font-size: 0.875rem;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 0.15rem 0.75rem;
    font-size: 0.8125rem;
    color: var(--muted);
  }
  .actions {
    display: flex;
    gap: 0.25rem;
    flex: none;
  }
  @media (max-width: 640px) {
    .row {
      flex-wrap: wrap;
      gap: 0;
    }
    .actions {
      width: 100%;
      padding: 0 0 0.6rem 1.25rem;
    }
  }
</style>
