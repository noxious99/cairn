<script lang="ts">
  import { api, type TagCount } from '../lib/api';
  import { counts, fail } from '../lib/state.svelte';

  let tags = $state<TagCount[]>([]);
  let loaded = $state(false);
  const most = $derived(Math.max(1, ...tags.map((t) => t.count)));

  $effect(() => {
    void counts.version;
    api
      .tags()
      .then((t) => (tags = t))
      .catch(fail)
      .finally(() => (loaded = true));
  });
</script>

<section class="view">
  <h1 class="head">Tags</h1>
  {#if loaded && tags.length === 0}
    <p class="empty">No tags yet. Add them when saving a note, or write #tag anywhere in its text.</p>
  {:else}
    <ul class="tags">
      {#each tags as t (t.tag)}
        <li>
          <a href="#/search?q={encodeURIComponent('#' + t.tag)}">#{t.tag}</a>
          <span class="bar" style:width="{(t.count / most) * 100}%" aria-hidden="true"></span>
          <span class="muted">{t.count}</span>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .head {
    margin: 0.5rem 0 1rem;
  }
  .tags {
    list-style: none;
    padding: 0;
    margin: 0;
    max-width: 36rem;
    display: grid;
    gap: 0.15rem;
  }
  li {
    display: grid;
    grid-template-columns: 12rem 1fr 3rem;
    align-items: center;
    gap: 0.75rem;
    padding: 0.3rem 0;
  }
  li a {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .bar {
    height: 0.4rem;
    background: var(--stone);
    border-radius: 1px;
    min-width: 2px;
  }
  @media (max-width: 640px) {
    li {
      grid-template-columns: 1fr 5rem 2rem;
    }
  }
</style>
