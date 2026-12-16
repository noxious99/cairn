<script lang="ts">
  // One note: read it, edit it, and see what it connects to.
  import { ApiError, KINDS, STATUSES, api, type Kind, type NoteDto, type NotePatch, type Status } from '../lib/api';
  import { longDate, renderMarkdown, repoName, shortDate } from '../lib/format';
  import Stones from '../lib/Stones.svelte';
  import { changed, fail, go, toast } from '../lib/state.svelte';

  let { id }: { id: string } = $props();

  let note = $state<NoteDto | null>(null);
  let missing = $state(false);
  let editing = $state(false);
  let body = $state('');
  let title = $state('');
  let tags = $state('');
  let saving = $state(false);
  let saveTimer: ReturnType<typeof setTimeout> | undefined;

  const kindLabels: Record<Kind, string> = { note: 'Note', snippet: 'Snippet', idea: 'Idea', fix: 'Fix', todo: 'To do' };
  const statusLabels: Record<Status, string> = { inbox: 'Inbox', active: 'Active', done: 'Done', archived: 'Archived' };

  /** Notes titled from their first line would show it twice; drop it from the body. */
  function withoutTitleLine(text: string, heading: string): string {
    const [first, ...rest] = text.split('\n');
    const bare = first.replace(/^[#>*\-\s]+/, '').trim();
    return bare === heading.trim() ? rest.join('\n').replace(/^\s*\n/, '') : text;
  }

  function take(n: NoteDto) {
    note = n;
    body = n.body;
    title = n.meta.title;
    tags = (n.meta.tags ?? []).join(', ');
  }

  async function load() {
    try {
      take(await api.get(id));
      void api.opened(id).catch(() => {});
      editing = !note!.body.trim();
    } catch (e) {
      if (e instanceof ApiError && e.status === 404) missing = true;
      else fail(e);
    }
  }

  $effect(() => {
    void id;
    note = null;
    missing = false;
    void load();
    return () => clearTimeout(saveTimer);
  });

  async function save(patch: NotePatch) {
    if (!note) return;
    saving = true;
    try {
      const updated = await api.update(note.id, patch, note.version);
      const keepBody = body;
      take(updated);
      if (patch.body === undefined) body = keepBody;
      changed();
    } catch (e) {
      if (e instanceof ApiError && e.status === 409) {
        toast('This note was changed somewhere else.', { error: true, action: { label: 'Reload', run: load } });
      } else fail(e);
    } finally {
      saving = false;
    }
  }

  function bodyChanged() {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => void save({ body }), 800);
  }

  function saveTitle() {
    if (note && title.trim() !== note.meta.title) void save({ title });
  }

  function saveTags() {
    const list = tags.split(',').map((t) => t.trim()).filter(Boolean);
    if (note && list.join(',') !== (note.meta.tags ?? []).join(',')) void save({ tags: list });
  }

  async function snooze(days?: number) {
    if (!note) return;
    try {
      take(await api.snooze(note.id, days));
      changed();
      toast(`Comes back ${shortDate(note!.meta.resurface!)}`);
    } catch (e) {
      fail(e);
    }
  }

  async function trash() {
    if (!note) return;
    const { id: noteId, meta } = note;
    try {
      await api.trash(noteId);
      changed();
      toast(`Moved to trash: ${meta.title}`, {
        action: { label: 'Undo', run: () => void api.restore(noteId).then(() => { changed(); go(`#/note/${noteId}`); }, fail) },
      });
      history.length > 1 ? history.back() : go('#/inbox');
    } catch (e) {
      fail(e);
    }
  }

  function finishEditing() {
    clearTimeout(saveTimer);
    if (note && body !== note.body) void save({ body });
    editing = false;
  }
</script>

{#if missing}
  <section class="view">
    <h1>Note not found</h1>
    <p class="empty">It may have been moved to the trash. <a href="#/inbox">Back to the inbox</a></p>
  </section>
{:else if note}
  <article class="view note">
    <header>
      <div class="kind-line">
        <span class="blaze {note.meta.kind}"></span>
        <select
          class="kind"
          aria-label="Kind"
          value={note.meta.kind}
          onchange={(e) => save({ kind: (e.currentTarget as HTMLSelectElement).value as Kind })}
        >
          {#each KINDS as k (k)}<option value={k}>{kindLabels[k]}</option>{/each}
        </select>
        <span class="muted small">{note.short_id}</span>
        {#if saving}<span class="muted small">Saving…</span>{/if}
      </div>
      <textarea
        class="title"
        rows="1"
        bind:value={title}
        aria-label="Title"
        onblur={saveTitle}
        onkeydown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            (e.currentTarget as HTMLTextAreaElement).blur();
          }
        }}
      ></textarea>
    </header>

    <div class="layout">
      <div class="content">
        {#if editing}
          {#await import('../lib/Editor.svelte')}
            <p class="muted">Opening the editor…</p>
          {:then { default: Editor }}
            <Editor bind:value={body} onchange={bodyChanged} autofocus placeholder="Write here. Markdown works; [[Title]] links to another note." />
          {/await}
          <div class="edit-bar">
            <button class="btn" onclick={finishEditing}>Done editing</button>
            <span class="muted small">Saves as you type</span>
          </div>
        {:else}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="markdown" ondblclick={() => (editing = true)}>
            {@html renderMarkdown(withoutTitleLine(note.body, note.meta.title), note.links)}
          </div>
          <button class="btn edit" onclick={() => (editing = true)}>Edit</button>
        {/if}

        {#if note.backlinks.length || note.links.length}
          <div class="connections">
            {#if note.backlinks.length}
              <div>
                <h3>Linked from</h3>
                <ul>
                  {#each note.backlinks as b (b.id)}<li><a href="#/note/{b.id}">{b.title}</a></li>{/each}
                </ul>
              </div>
            {/if}
            {#if note.links.length}
              <div>
                <h3>Links to</h3>
                <ul>
                  {#each note.links as l (l.target)}
                    <li>
                      {#if l.id}<a href="#/note/{l.id}">{l.target}</a>
                      {:else}<a class="missing" href="#/new?title={encodeURIComponent(l.target)}">{l.target}</a>
                        <span class="muted small">not written yet</span>{/if}
                    </li>
                  {/each}
                </ul>
              </div>
            {/if}
          </div>
        {/if}
      </div>

      <aside class="side">
        <div class="group">
          <span class="label">Status</span>
          <div class="segmented" role="radiogroup" aria-label="Status">
            {#each STATUSES as s (s)}
              <button role="radio" aria-checked={note.meta.status === s} onclick={() => save({ status: s })}>{statusLabels[s]}</button>
            {/each}
          </div>
        </div>

        <div class="group row">
          <span class="label">Priority</span>
          <Stones level={note.meta.priority} onset={(p) => save({ priority: p })} />
        </div>

        <label class="group">
          <span class="label">Tags</span>
          <input class="field" bind:value={tags} placeholder="rust, parser" onblur={saveTags}
            onkeydown={(e) => e.key === 'Enter' && (e.currentTarget as HTMLInputElement).blur()} />
        </label>

        <div class="group">
          <span class="label">Review</span>
          {#if note.meta.resurface}
            <span>Comes back {shortDate(note.meta.resurface)}</span>
          {:else}
            <span class="muted">Not scheduled</span>
          {/if}
          <div class="buttons">
            <button class="btn" onclick={() => snooze(1)}>Tomorrow</button>
            <button class="btn" onclick={() => snooze(7)}>Next week</button>
            <button class="btn" onclick={() => snooze()} title="3, 7, 21, then 60 days">Later</button>
          </div>
        </div>

        <dl class="facts small">
          {#if note.meta.source.url}
            <dt>From</dt><dd><a href={note.meta.source.url} target="_blank" rel="noopener noreferrer">{note.meta.source.title || note.meta.source.url}</a></dd>
          {/if}
          {#if note.meta.source.repo}
            <dt>Repo</dt><dd title={note.meta.source.repo}>{repoName(note.meta.source.repo)}{note.meta.source.branch ? ` (${note.meta.source.branch})` : ''}</dd>
          {/if}
          <dt>Saved</dt><dd>{longDate(note.meta.created)} <span class="muted">via {note.meta.source.type}</span></dd>
          <dt>Changed</dt><dd>{longDate(note.meta.updated)}</dd>
        </dl>

        <button class="btn danger quiet" onclick={trash}>Move to trash</button>
      </aside>
    </div>
  </article>
{/if}

<style>
  .note header {
    margin: 0.25rem 0 1rem;
  }
  .kind-line {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }
  .kind {
    border: 0;
    background: transparent;
    font-weight: 700;
    font-size: 0.875rem;
    color: var(--muted);
    cursor: pointer;
    padding: 0;
  }
  .title {
    width: 100%;
    resize: none;
    overflow: hidden;
    field-sizing: content;
    border: 0;
    background: transparent;
    font-size: 2.125rem;
    font-weight: 800;
    letter-spacing: -0.02em;
    line-height: 1.15;
    padding: 0.25rem 0 0;
    margin-top: 0.25rem;
  }
  .title:focus {
    outline: none;
    box-shadow: 0 2px 0 var(--accent);
  }
  .layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 15rem;
    gap: 2.5rem;
  }
  .content {
    min-width: 0;
  }
  .edit {
    margin-top: 1rem;
  }
  .edit-bar {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    margin-top: 0.75rem;
  }
  .connections {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(14rem, 1fr));
    gap: 1.5rem;
    margin-top: 2.5rem;
    padding-top: 1rem;
    border-top: 1px solid var(--rule);
  }
  .connections ul {
    list-style: none;
    padding: 0;
    margin: 0.4rem 0 0;
    display: grid;
    gap: 0.25rem;
  }
  .connections .missing {
    color: var(--muted);
  }
  .side {
    display: grid;
    gap: 1.25rem;
    align-content: start;
  }
  .group {
    display: grid;
    gap: 0.35rem;
  }
  .group.row {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .label {
    font-weight: 700;
    font-size: 0.8125rem;
    color: var(--muted);
  }
  .segmented {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .segmented button {
    border: 0;
    background: var(--surface);
    padding: 0.35rem 0.25rem 0.25rem;
    font-size: 0.8125rem;
    font-weight: 600;
    cursor: pointer;
    color: var(--muted);
  }
  .segmented button:nth-child(odd) {
    border-right: 1px solid var(--rule);
  }
  .segmented button:nth-child(-n + 2) {
    border-bottom: 1px solid var(--rule);
  }
  .segmented button[aria-checked='true'] {
    background: var(--ink);
    color: var(--page);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
  }
  .facts {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.3rem 0.75rem;
    margin: 0;
    color: var(--muted);
  }
  .facts dd {
    margin: 0;
    color: var(--ink);
    overflow-wrap: anywhere;
  }
  @media (max-width: 860px) {
    .layout {
      grid-template-columns: 1fr;
      gap: 2rem;
    }
    .side {
      border-top: 1px solid var(--rule);
      padding-top: 1.25rem;
    }
    .title {
      font-size: 1.625rem;
    }
  }
</style>
