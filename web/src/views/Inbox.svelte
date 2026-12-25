<script lang="ts">
  // New notes land here. Keep them (active), finish them (done) or archive them.
  import type { Hit } from '../lib/api';
  import Capture from '../lib/Capture.svelte';
  import NoteRow from '../lib/NoteRow.svelte';
  import Skeleton from '../lib/Skeleton.svelte';
  import { counts, fail } from '../lib/state.svelte';
  import { store } from '../lib/store';

  let hits = $state<Hit[]>([]);
  let loaded = $state(false);

  $effect(() => {
    void counts.version;
    store
      .search('is:inbox', 'recent', 200)
      .then((h) => (hits = h))
      .catch(fail)
      .finally(() => (loaded = true));
  });
</script>

<section class="view">
  <div class="desktop-only">
    <Capture />
  </div>

  <header class="head">
    <h1>Inbox</h1>
    {#if hits.length}<span class="muted">{hits.length}</span>{/if}
  </header>

  {#if !loaded}
    <Skeleton rows={5} label="Loading the inbox" />
  {:else if hits.length === 0}
    <p class="empty">
      Inbox is clear. New notes wait here until you keep, finish or archive them.
    </p>
  {:else}
    <ul class="list">
      {#each hits as hit, i (hit.id)}
        <NoteRow
          bind:hit={hits[i]}
          triage
          keeps={(h) => h.status === 'inbox'}
          onremove={(h) => (hits = hits.filter((x) => x.id !== h.id))}
        />
      {/each}
    </ul>
  {/if}
</section>

<style>
  .head {
    display: flex;
    align-items: baseline;
    gap: 0.6rem;
    margin: 2rem 0 0.5rem;
  }
  .desktop-only {
    margin-top: 0.25rem;
  }
  @media (max-width: 640px) {
    .desktop-only {
      display: none;
    }
    .head {
      margin-top: 0.5rem;
    }
  }
</style>
