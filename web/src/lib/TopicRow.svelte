<script lang="ts">
  // One topic on the Topics page: its group (a menu), rename (renaming to an
  // existing topic merges them), delete, and Cairn's guess for an ungrouped one.
  import { api } from './api';
  import Icon from './Icon.svelte';
  import { changed, fail, toast } from './state.svelte';
  import { tip } from './tip';
  import { cleanTopic, groupSlug, loadTopics, topics } from './topics.svelte';

  let { tag, count, group = null, suggest = null }: { tag: string; count: number; group?: string | null; suggest?: string | null } = $props();

  let renaming = $state(false);
  let draft = $state('');
  let confirmDelete = $state(false);
  let busy = $state(false);

  async function run(f: () => Promise<unknown>, done?: string) {
    busy = true;
    try {
      await f();
      await loadTopics();
      changed();
      if (done) toast(done);
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }

  const place = (to: string | null) => run(() => api.placeTopic(tag, to), to ? `#${tag} is in ${to}` : `#${tag} is in no group`);

  function rename() {
    const to = cleanTopic(draft);
    renaming = false;
    if (!to || to === tag) return;
    const merging = topics.data.groups.some((g) => g.tags.some((t) => t.tag === to)) || topics.data.ungrouped.some((t) => t.tag === to);
    void run(() => api.renameTopic(tag, to), merging ? `Merged #${tag} into #${to}` : `Renamed to #${to}`);
  }
</script>

<li class="topic" class:busy>
  {#if renaming}
    <!-- svelte-ignore a11y_autofocus -->
    <input
      class="field"
      bind:value={draft}
      autofocus
      aria-label="New name for {tag}"
      onkeydown={(e) => {
        if (e.key === 'Enter') rename();
        if (e.key === 'Escape') {
          e.stopPropagation();
          renaming = false;
        }
      }}
      onblur={rename}
    />
  {:else}
    <a class="name" href="#/search?q={encodeURIComponent('tag:' + tag)}">#{tag}</a>
    <span class="count small muted">{count}</span>
  {/if}

  <div class="acts">
    {#if suggest && !group}
      <button class="btn suggest" disabled={busy} onclick={() => place(suggest)}>Put in {suggest}</button>
    {/if}
    <select
      aria-label="Group for {tag}"
      value={group ?? ''}
      disabled={busy || topics.data.groups.length === 0}
      onchange={(e) => place((e.currentTarget as HTMLSelectElement).value || null)}
    >
      <option value="">No group</option>
      {#each topics.data.groups as g (groupSlug(g.name))}
        <option value={g.name}>{g.name}</option>
      {/each}
    </select>
    {#if confirmDelete}
      <span class="small">Take #{tag} off {count} {count === 1 ? 'note' : 'notes'}?</span>
      <button class="btn danger" onclick={() => run(() => api.deleteTopic(tag), `Deleted #${tag}`)}>Delete</button>
      <button class="btn quiet" onclick={() => (confirmDelete = false)}>Keep</button>
    {:else}
      <button class="icon-btn" use:tip={{ label: 'Rename or merge' }} onclick={() => ((draft = tag), (renaming = true))}><Icon name="pencil" /></button>
      <button class="icon-btn danger" use:tip={{ label: 'Delete topic' }} onclick={() => (confirmDelete = true)}><Icon name="trash" /></button>
    {/if}
  </div>
</li>

<style>
  .topic {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.35rem 0.6rem;
    padding: 0.35rem 0;
    border-top: 1px solid var(--rule);
  }
  .topic.busy {
    opacity: 0.6;
  }
  .name {
    color: var(--ink);
    font-weight: 600;
    text-decoration: none;
  }
  .name:hover {
    text-decoration: underline;
  }
  .field {
    flex: 1 1 8rem;
    padding: 0.2rem 0.5rem 0.1rem;
  }
  .acts {
    margin-left: auto;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem;
  }
  select {
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    background: var(--page);
    padding: 0.2rem 0.4rem 0.1rem;
    font-size: 0.8125rem;
    max-width: 9rem;
  }
  .suggest {
    font-size: 0.8125rem;
    padding: 0.15em 0.6em 0.05em;
  }
  .icon-btn {
    width: 1.75rem;
    height: 1.75rem;
  }
</style>
