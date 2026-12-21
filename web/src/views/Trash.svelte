<script lang="ts">
  import Skeleton from '../lib/Skeleton.svelte';
  // Deleted notes wait here: restore them, delete them for good, or empty the trash.
  // Anything left is removed automatically after 30 days.
  import { api, type Hit } from '../lib/api';
  import { age } from '../lib/format';
  import Icon from '../lib/Icon.svelte';
  import NoteRow from '../lib/NoteRow.svelte';
  import { tip } from '../lib/tip';
  import { changed, counts, fail, go, toast } from '../lib/state.svelte';

  let hits = $state<Hit[]>([]);
  let loaded = $state(false);
  let confirmEmpty = $state(false);
  let confirmOne = $state<string | null>(null);

  $effect(() => {
    void counts.version;
    api
      .trashed()
      .then((h) => (hits = h))
      .catch(fail)
      .finally(() => (loaded = true));
  });

  function deletedWhen(hit: Hit): string {
    const when = age(hit.deleted_at ?? hit.updated);
    return when === 'now' ? 'deleted just now' : /^\d/.test(when) ? `deleted ${when} ago` : `deleted ${when}`;
  }

  async function restore(hit: Hit) {
    try {
      await api.restore(hit.id);
      hits = hits.filter((h) => h.id !== hit.id);
      changed();
      toast(`Restored: ${hit.title}`, { action: { label: 'Open', run: () => go(`#/note/${hit.id}`) } });
    } catch (e) {
      fail(e);
    }
  }

  async function purge(hit: Hit) {
    try {
      await api.purge(hit.id);
      hits = hits.filter((h) => h.id !== hit.id);
      confirmOne = null;
      changed();
      toast(`Deleted for good: ${hit.title}`);
    } catch (e) {
      fail(e);
    }
  }

  async function empty() {
    try {
      const { deleted } = await api.emptyTrash();
      hits = [];
      confirmEmpty = false;
      changed();
      toast(`Trash emptied: ${deleted} ${deleted === 1 ? 'note' : 'notes'} deleted for good`);
    } catch (e) {
      fail(e);
    }
  }
</script>

<section class="view">
  <header class="head">
    <h1>Trash</h1>
    {#if hits.length}<span class="muted">{hits.length}</span>{/if}
    {#if hits.length}
      <div class="empty-trash">
        {#if confirmEmpty}
          <span>Delete {hits.length} {hits.length === 1 ? 'note' : 'notes'} for good?</span>
          <button class="btn danger" onclick={empty}>Empty trash</button>
          <button class="btn quiet" onclick={() => (confirmEmpty = false)}>Cancel</button>
        {:else}
          <button class="btn danger" onclick={() => (confirmEmpty = true)}>Empty trash</button>
        {/if}
      </div>
    {/if}
  </header>

  {#if !loaded}
    <Skeleton rows={4} label="Loading the trash" />
  {:else if hits.length === 0}
    <p class="empty">Trash is empty. Deleted notes stay here for 30 days, so you can restore them.</p>
  {:else}
    <p class="muted small note">Notes are deleted for good 30 days after they were moved here.</p>
    <ul class="list">
      {#each hits as hit (hit.id)}
        <NoteRow {hit} link={false}>
          {#snippet actions(h)}
            {#if confirmOne === h.id}
              <button class="btn danger" onclick={() => purge(h)}>Delete for good</button>
              <button class="btn quiet" onclick={() => (confirmOne = null)}>Cancel</button>
            {:else}
              <span class="muted small when">{deletedWhen(h)}</span>
              <button class="icon-btn" use:tip={{ label: 'Restore' }} onclick={() => restore(h)}><Icon name="restore" /></button>
              <button class="btn quiet forever" onclick={() => (confirmOne = h.id)}>Delete forever</button>
            {/if}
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
    flex-wrap: wrap;
    gap: 0.6rem;
    margin: 0.5rem 0 0.5rem;
    max-width: 52rem;
  }
  .empty-trash {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 0.4rem;
    flex-wrap: wrap;
  }
  .note {
    margin: 0 0 0.75rem;
  }
  .forever {
    color: var(--danger);
  }
  .when {
    align-self: center;
    margin-left: 0.5rem;
    margin-right: 0.25rem;
    white-space: nowrap;
  }
</style>
