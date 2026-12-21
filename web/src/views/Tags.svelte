<script lang="ts">
  // Topics: the tags added to notes as chips, sorted into groups. A note shows
  // under every group one of its topics is in. Hashtags written in the text are
  // listed apart, and become topics only when you say so.
  import { api } from '../lib/api';
  import Icon from '../lib/Icon.svelte';
  import Skeleton from '../lib/Skeleton.svelte';
  import { changed, fail, toast } from '../lib/state.svelte';
  import { tip } from '../lib/tip';
  import { groupSlug, loadTopics, topics } from '../lib/topics.svelte';
  import TopicRow from '../lib/TopicRow.svelte';

  let newGroup = $state('');
  let renamingGroup = $state<string | null>(null);
  let groupDraft = $state('');
  let deletingGroup = $state<string | null>(null);

  $effect(() => {
    void loadTopics();
  });

  async function run(f: () => Promise<unknown>, done?: string) {
    try {
      await f();
      await loadTopics();
      changed();
      if (done) toast(done);
    } catch (e) {
      fail(e);
    }
  }

  function addGroup(e: SubmitEvent) {
    e.preventDefault();
    const name = newGroup.trim();
    if (!name) return;
    newGroup = '';
    void run(() => api.createGroup(name));
  }

  function renameGroup(from: string) {
    const to = groupDraft.trim();
    renamingGroup = null;
    if (to && to !== from) void run(() => api.renameGroup(from, to));
  }

  function move(name: string, step: number) {
    const names = topics.data.groups.map((g) => g.name);
    const i = names.indexOf(name);
    const j = i + step;
    if (j < 0 || j >= names.length) return;
    [names[i], names[j]] = [names[j], names[i]];
    void run(() => api.orderGroups(names));
  }
</script>

<section class="view wide topics">
  <header class="head">
    <h1>Topics</h1>
    <p class="muted">
      Topics are the tags you add to a note as chips. Put them in groups and they show as a tree in the menu; a note shows
      under every group its topics are in.
    </p>
  </header>

  <form class="new" onsubmit={addGroup}>
    <input class="field" bind:value={newGroup} placeholder="New group, e.g. Projects" aria-label="New group name" />
    <button class="btn primary" disabled={!newGroup.trim()}><Icon name="plus" size="1rem" />Add group</button>
  </form>

  {#if !topics.loaded && topics.error}
    <div class="failed">
      <p>Couldn't load topics: {topics.error}.</p>
      <p class="small muted">If it says "no such endpoint", the server is older than this app; deploy the new server, then try again.</p>
      <button class="btn" onclick={() => loadTopics()}>Try again</button>
    </div>
  {:else if !topics.loaded}
    <Skeleton rows={4} label="Loading topics" />
  {:else}
    {#if topics.data.groups.length === 0 && topics.data.ungrouped.length === 0 && topics.data.hashtags.length === 0}
      <p class="empty">No topics yet. Add one to a note with <strong>+ topic</strong> under the text when you save it.</p>
    {/if}

    <div class="groups">
      {#each topics.data.groups as g, i (groupSlug(g.name))}
        <section class="group">
          <header>
            {#if renamingGroup === g.name}
              <!-- svelte-ignore a11y_autofocus -->
              <input
                class="field"
                bind:value={groupDraft}
                autofocus
                aria-label="New name for {g.name}"
                onkeydown={(e) => {
                  if (e.key === 'Enter') renameGroup(g.name);
                  if (e.key === 'Escape') {
                    e.stopPropagation();
                    renamingGroup = null;
                  }
                }}
                onblur={() => renameGroup(g.name)}
              />
            {:else}
              <h2><a href="#/search?q={encodeURIComponent('group:' + groupSlug(g.name))}">{g.name}</a></h2>
              <span class="count muted">{g.count} {g.count === 1 ? 'note' : 'notes'}</span>
            {/if}
            <span class="tools">
              <button class="icon-btn" use:tip={{ label: 'Move up' }} disabled={i === 0} onclick={() => move(g.name, -1)}>↑</button>
              <button class="icon-btn" use:tip={{ label: 'Move down' }} disabled={i === topics.data.groups.length - 1} onclick={() => move(g.name, 1)}>↓</button>
              <button class="icon-btn" use:tip={{ label: 'Rename group' }} onclick={() => ((groupDraft = g.name), (renamingGroup = g.name))}><Icon name="pencil" /></button>
              <button class="icon-btn danger" use:tip={{ label: 'Delete group' }} onclick={() => (deletingGroup = g.name)}><Icon name="trash" /></button>
            </span>
          </header>
          {#if deletingGroup === g.name}
            <p class="confirm small">
              Delete {g.name}? Its topics stay on their notes, without a group.
              <button class="btn danger" onclick={() => run(() => api.deleteGroup(g.name), `Deleted ${g.name}`)}>Delete</button>
              <button class="btn quiet" onclick={() => (deletingGroup = null)}>Keep</button>
            </p>
          {/if}
          {#if g.tags.length}
            <ul>
              {#each g.tags as t (t.tag)}
                <TopicRow tag={t.tag} count={t.count} group={g.name} />
              {/each}
            </ul>
          {:else}
            <p class="small muted">No topics here yet. Pick {g.name} in a topic's menu to move it here.</p>
          {/if}
        </section>
      {/each}
    </div>

    {#if topics.data.ungrouped.length}
      <section class="loose">
        <h2>Not in a group</h2>
        <p class="small muted">New topics wait here. Where Cairn can tell from the topics they're used with, it suggests a group.</p>
        <ul>
          {#each topics.data.ungrouped as t (t.tag)}
            <TopicRow tag={t.tag} count={t.count} suggest={t.suggest} />
          {/each}
        </ul>
      </section>
    {/if}

    {#if topics.data.hashtags.length}
      <section class="loose">
        <h2>Hashtags in the text</h2>
        <p class="small muted">
          Words written as #word inside notes. Search finds them, but they're not topics, so they stay out of the menu.
          Make one a topic to add it to every note it's written in.
        </p>
        <ul>
          {#each topics.data.hashtags as h (h.tag)}
            <li class="hashtag">
              <a href="#/search?q={encodeURIComponent('#' + h.tag)}">#{h.tag}</a>
              <span class="small muted">{h.count} {h.count === 1 ? 'note' : 'notes'}</span>
              <button class="btn" onclick={() => run(() => api.adoptHashtag(h.tag), `#${h.tag} is a topic now`)}>Make it a topic</button>
            </li>
          {/each}
        </ul>
      </section>
    {/if}
  {/if}
</section>

<style>
  .failed {
    display: grid;
    gap: 0.5rem;
    justify-items: start;
    max-width: 40rem;
  }
  .failed p {
    margin: 0;
  }
  .head {
    margin: 0.5rem 0 1.25rem;
  }
  .head p {
    margin: 0.35rem 0 0;
    max-width: 64ch;
  }
  .new {
    display: flex;
    gap: 0.5rem;
    max-width: 30rem;
    margin-bottom: 1.5rem;
  }
  .groups {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(19rem, 1fr));
    gap: 1rem;
    align-items: start;
  }
  .group,
  .loose {
    padding: 0.9rem 1rem 0.6rem;
    border: 1px solid var(--rule);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }
  .group header {
    display: flex;
    align-items: baseline;
    gap: 0.6rem;
    margin-bottom: 0.5rem;
  }
  .group h2 a {
    color: var(--ink);
    text-decoration: none;
  }
  .group h2 a:hover {
    text-decoration: underline;
  }
  .tools {
    margin-left: auto;
    display: flex;
    gap: 0.1rem;
  }
  .tools .icon-btn {
    width: 1.75rem;
    height: 1.75rem;
  }
  .tools .icon-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .confirm {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem;
    margin: 0 0 0.5rem;
  }
  .loose {
    margin-top: 1.25rem;
    max-width: 52rem;
  }
  .loose h2 {
    font-size: 1.375rem;
  }
  .loose > p {
    margin: 0.2rem 0 0.6rem;
  }
  .hashtag {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.6rem;
    padding: 0.4rem 0;
    border-top: 1px solid var(--rule);
  }
  .hashtag a {
    font-weight: 600;
    color: var(--ink);
  }
  .hashtag .btn {
    margin-left: auto;
    font-size: 0.8125rem;
  }
</style>
