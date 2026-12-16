<script lang="ts">
  // New notes land here. Keep them (active), finish them (done) or archive them.
  import { api, type Hit, type Status } from '../lib/api';
  import Capture from '../lib/Capture.svelte';
  import NoteRow from '../lib/NoteRow.svelte';
  import { changed, counts, fail, toast, trashNote } from '../lib/state.svelte';

  let hits = $state<Hit[]>([]);
  let loaded = $state(false);

  $effect(() => {
    void counts.version;
    api
      .search('is:inbox', 'recent', 200)
      .then((h) => (hits = h))
      .catch(fail)
      .finally(() => (loaded = true));
  });

  const verbs: Record<Status, string> = { active: 'Kept', done: 'Done', archived: 'Archived', inbox: 'Back in inbox' };

  async function remove(hit: Hit) {
    hits = hits.filter((h) => h.id !== hit.id);
    try {
      await trashNote(hit.id, hit.title, api);
    } catch (e) {
      fail(e);
      changed();
    }
  }

  async function move(hit: Hit, status: Status) {
    hits = hits.filter((h) => h.id !== hit.id);
    try {
      await api.update(hit.id, { status });
      changed();
      toast(`${verbs[status]}: ${hit.title}`, {
        action: {
          label: 'Undo',
          run: () => void api.update(hit.id, { status: 'inbox' }).then(changed, fail),
        },
      });
    } catch (e) {
      fail(e);
      changed();
    }
  }
</script>

<section class="view">
  <div class="desktop-only">
    <Capture />
  </div>

  <header class="head">
    <h1>Inbox</h1>
    {#if hits.length}<span class="muted">{hits.length}</span>{/if}
  </header>

  {#if loaded && hits.length === 0}
    <p class="empty">
      Inbox is clear. New notes wait here until you keep, finish or archive them.
    </p>
  {:else}
    <ul class="list">
      {#each hits as hit (hit.id)}
        <NoteRow {hit}>
          {#snippet actions(h)}
            <button class="btn quiet" onclick={() => move(h, 'active')} title="Keep it, out of the inbox">Keep</button>
            <button class="btn quiet" onclick={() => move(h, 'done')}>Done</button>
            <button class="btn quiet" onclick={() => move(h, 'archived')}>Archive</button>
            <button class="btn quiet danger" onclick={() => remove(h)}>Delete</button>
          {/snippet}
        </NoteRow>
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
