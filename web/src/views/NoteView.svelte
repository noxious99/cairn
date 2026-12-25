<script lang="ts">
  // One note: read it, edit it, and see what it connects to.
  import { KINDS, STATUSES, type Kind, type LocalNote, type NotePatch, type Status } from '../lib/api';
  import { NoteSaver, openNotes, pendingMeta, type SaveState } from '../lib/autosave.svelte';
  import { longDate, renderMarkdown, repoName, shortDate } from '../lib/format';
  import NoteSkeleton from '../lib/NoteSkeleton.svelte';
  import Stones from '../lib/Stones.svelte';
  import TopicPicker from '../lib/TopicPicker.svelte';
  import Icon from '../lib/Icon.svelte';
  import { KEYS, typingIn } from '../lib/shortcuts';
  import { back, counts, fail, go, net, peek, toast, trashNote } from '../lib/state.svelte';
  import { store } from '../lib/store';
  import { tip } from '../lib/tip';
  import { untrack } from 'svelte';

  // `panel`: shown in the side panel next to a list, rather than as its own page.
  let { id, panel = false }: { id: string; panel?: boolean } = $props();

  let note = $state<LocalNote | null>(null);
  let missing = $state(false);
  let editing = $state(false);
  // What's being edited. Only replaced when the note was changed from outside.
  let body = $state('');
  let title = $state('');
  let tags = $state<string[]>([]);
  let saver = $state<NoteSaver | null>(null);
  let editor = $state<{ reset(text: string): void }>();

  const statusKeys: Record<string, Status> = { [KEYS.keep]: 'active', [KEYS.done]: 'done', [KEYS.archive]: 'archived', [KEYS.inbox]: 'inbox' };
  const kindLabels: Record<Kind, string> = { note: 'Note', snippet: 'Snippet', idea: 'Idea', fix: 'Fix', todo: 'To do' };
  const statusLabels: Record<Status, string> = { inbox: 'Inbox', active: 'Active', done: 'Done', archived: 'Archived' };
  const saveLabels: Record<SaveState, string> = {
    saved: 'Saved',
    waiting: 'Saving…',
    failed: 'Not saved',
  };

  /** Notes titled from their first line would show it twice; drop it from the body. */
  function withoutTitleLine(text: string, heading: string): string {
    const [first, ...rest] = text.split('\n');
    const bare = first.replace(/^[#>*\-\s]+/, '').trim();
    return bare === heading.trim() ? rest.join('\n').replace(/^\s*\n/, '') : text;
  }

  /** Show the note as it is now, with changes still queued on top. */
  function show(n: LocalNote, text: string | null) {
    const before = note?.meta.title;
    note = { ...n, meta: { ...n.meta, ...pendingMeta(saver?.unsaved ?? {}) } };
    if (before === undefined || title.trim() === before) title = note.meta.title;
    tags = [...(note.meta.tags ?? [])];
    if (text !== null) {
      body = text;
      editor?.reset(text);
    }
  }

  async function load() {
    const wanted = id;
    try {
      const n = await store.get(wanted);
      if (wanted !== id) return;
      if (!n) return void (missing = true);
      saver = new NoteSaver(n.id, n, show);
      show(n, n.body);
      editing = !n.body.trim();
      void store.opened(wanted).catch(() => {});
    } catch (e) {
      fail(e);
    }
  }

  // Changed in another window, on another device, or by a list row.
  $effect(() => {
    void counts.version;
    const s = untrack(() => saver);
    if (!s) return;
    s.refresh().then((n) => {
      if (saver === s && !n && !s.dirty) missing = true;
    }, fail);
  });

  $effect(() => {
    void id;
    untrack(() => {
      note = null;
      saver = null;
      missing = false;
      void load();
    });
    // Changes from a list row go through this note's saver while it's open.
    const fromElsewhere = (patch: NotePatch) => {
      set(patch);
      return saver?.flush() ?? Promise.resolve();
    };
    openNotes.set(id, fromElsewhere);
    // Leaving the note (or switching to another): save what's left.
    return () =>
      untrack(() => {
        if (openNotes.get(id) === fromElsewhere) openNotes.delete(id);
        commitTitle();
        void saver?.flush();
      });
  });

  // Closing or hiding the page: save now.
  $effect(() => {
    const leave = () => void saver?.flush();
    const hide = () => document.visibilityState === 'hidden' && leave();
    document.addEventListener('visibilitychange', hide);
    window.addEventListener('pagehide', leave);
    return () => {
      document.removeEventListener('visibilitychange', hide);
      window.removeEventListener('pagehide', leave);
    };
  });

  /** Change a detail at once: shown straight away, saved in turn. */
  function set(patch: NotePatch) {
    if (!note || !saver) return;
    note.meta = { ...note.meta, ...pendingMeta(patch) };
    saver.change(patch, 0);
  }

  function commitTitle() {
    if (note && saver && title.trim() !== note.meta.title) saver.change({ title }, 0);
  }

  async function snooze(days?: number) {
    if (!saver) return;
    try {
      const n = await saver.run(() => store.snooze(id, days));
      toast(`Comes back ${shortDate(n.meta.resurface!)}`);
    } catch (e) {
      fail(e);
    }
  }

  async function trash() {
    if (!note || !saver) return;
    try {
      await saver.flush();
      await trashNote(note.id, note.meta.title);
      close();
    } catch (e) {
      fail(e);
    }
  }

  /** The same part was changed here and somewhere else: which text stays? */
  async function settle(keep: 'mine' | 'theirs' | 'both') {
    try {
      await saver?.run(() => store.settle(id, keep));
    } catch (e) {
      fail(e);
    }
  }

  function finishEditing() {
    void saver?.flush();
    editing = false;
  }

  /** Close the panel, or leave the full page. */
  function close() {
    if (panel) peek(null);
    else back();
  }

  /** Click on the rendered text to edit it, unless it's a link, a checkbox or a selection. */
  function clickToEdit(e: MouseEvent) {
    const t = e.target as HTMLElement;
    if (t.closest('a, input, button') || getSelection()?.toString()) return;
    editing = true;
  }

  /** In the panel, links to other notes open in the panel too. */
  function followInPanel(e: MouseEvent) {
    if (!panel || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey) return;
    const href = (e.target as HTMLElement).closest('a')?.getAttribute('href') ?? '';
    const m = href.match(/^#\/note\/([^?]+)$/);
    if (m) {
      e.preventDefault();
      peek(decodeURIComponent(m[1]));
    }
  }

  function keydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || !note) return;
    if (e.key === KEYS.close) {
      e.preventDefault();
      const el = document.activeElement as HTMLElement | null;
      if (editing) finishEditing();
      else if (typingIn(el)) el?.blur();
      else close();
      return;
    }
    if (typingIn(e.target) || editing) return;
    if (e.key === KEYS.edit) editing = true;
    else if (panel && e.key === KEYS.full) go(`#/note/${id}`);
    // A list row showing this note handles the sorting keys itself.
    else if (document.querySelector(`[data-row="${CSS.escape(id)}"]`)) return;
    else if (statusKeys[e.key]) set({ status: statusKeys[e.key] });
    else if (e.key === KEYS.trash) void trash();
    else return;
    e.preventDefault();
  }
</script>

<svelte:window onkeydown={keydown} />

{#if missing}
  <section class="view note" class:panel>
    <div class="bar">
      {#if !panel}<button class="icon-btn back" use:tip={{ label: 'Back', key: KEYS.close }} onclick={close}><Icon name="back" /></button>{/if}
      <span class="spacer"></span>
      {#if panel}<button class="icon-btn" use:tip={{ label: 'Close', key: KEYS.close }} onclick={close}><Icon name="close" /></button>{/if}
    </div>
    <h1>Note not found</h1>
    <p class="empty">It may have been moved to the trash.</p>
  </section>
{:else if note}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
  <article class="view note" class:panel onclick={followInPanel}>
    <header>
      <div class="bar">
        <!-- On a phone the panel fills the screen, so it gets a back arrow rather than ×. -->
        <button class="icon-btn back" class:narrow-only={panel} use:tip={{ label: 'Back', key: KEYS.close }} onclick={close}><Icon name="back" /></button>
        <span class="blaze {note.meta.kind}"></span>
        <select
          class="kind"
          aria-label="Type"
          value={note.meta.kind}
          onchange={(e) => set({ kind: (e.currentTarget as HTMLSelectElement).value as Kind })}
        >
          {#each KINDS as k (k)}<option value={k}>{kindLabels[k]}</option>{/each}
        </select>
        <span class="muted small">{note.short_id}</span>
        {#if saver}
          <span class="save-state small" class:alert={saver.state === 'failed'} aria-live="polite">
            {saver.state === 'saved' && note.pending && net.offline ? 'Saved on this device' : saveLabels[saver.state]}
          </span>
        {/if}
        <span class="spacer"></span>
        <button class="icon-btn danger" use:tip={{ label: 'Move to trash', key: KEYS.trash }} onclick={trash}><Icon name="trash" /></button>
        {#if panel}
          <a class="icon-btn" href="#/note/{note.id}" use:tip={{ label: 'Full page', key: KEYS.full }}><Icon name="expand" /></a>
          <button class="icon-btn wide-only" use:tip={{ label: 'Close', key: KEYS.close }} onclick={close}><Icon name="close" /></button>
        {/if}
      </div>
      {#if note.theirs !== undefined}
        <div class="conflict small">
          <span>The same part of this note was changed on another device. You're looking at the text from this one.</span>
          <button class="btn" onclick={() => settle('mine')}>Keep this one</button>
          <button class="btn" onclick={() => settle('theirs')}>Use the other</button>
          <button class="btn" onclick={() => settle('both')}>Keep both</button>
          <details>
            <summary>Show the other text</summary>
            <pre>{note.theirs}</pre>
          </details>
        </div>
      {/if}
      <textarea
        class="title"
        rows="1"
        bind:value={title}
        aria-label="Title"
        onblur={commitTitle}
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
            <Editor bind:this={editor} bind:value={body} onchange={() => saver?.change({ body })} autofocus placeholder="Write here. Markdown works; [[Title]] links to another note." />
          {/await}
          <div class="edit-bar">
            <button class="btn" onclick={finishEditing}>Done <kbd>Esc</kbd></button>
            <span class="muted small">Saves as you type</span>
          </div>
        {:else}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <div class="markdown body" onclick={clickToEdit}>
            {#if body.trim()}
              {@html renderMarkdown(withoutTitleLine(body, note.meta.title), note.links)}
            {:else}
              <p class="muted">Empty. Click to write.</p>
            {/if}
          </div>
          <button class="btn quiet edit" onclick={() => (editing = true)}><Icon name="pencil" size="1rem" /> Edit <kbd>E</kbd></button>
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
        <div class="group status">
          <span class="label">Status</span>
          <div class="segmented" role="radiogroup" aria-label="Status">
            {#each STATUSES as s (s)}
              <button role="radio" aria-checked={note.meta.status === s} onclick={() => set({ status: s })}>{statusLabels[s]}</button>
            {/each}
          </div>
        </div>

        <div class="group row priority">
          <span class="label">Priority</span>
          <Stones level={note.meta.priority} onset={(p) => set({ priority: p })} />
        </div>

        <div class="group tags">
          <span class="label">Topics</span>
          <TopicPicker bind:tags text={body} onchange={(list) => set({ tags: list })} />
        </div>

        <div class="group review">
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
      </aside>
    </div>
  </article>
{:else}
  <section class="view note" class:panel><NoteSkeleton /></section>
{/if}

<style>
  .note header {
    margin: 0.25rem 0 1rem;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2rem;
  }
  .bar .back {
    margin-left: -0.5rem;
  }
  .spacer {
    flex: 1;
  }
  .narrow-only {
    display: none;
  }
  @media (max-width: 640px) {
    .narrow-only {
      display: grid;
    }
    .wide-only {
      display: none;
    }
  }
  .save-state {
    color: var(--muted);
    margin-left: 0.5rem;
  }
  .conflict {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    margin-top: 0.5rem;
    padding: 0.5rem 0.75rem;
    border-left: 3px solid var(--danger);
    background: var(--surface);
  }
  .conflict span {
    flex: 1;
    min-width: 12rem;
  }
  .conflict details {
    flex-basis: 100%;
  }
  .conflict summary {
    cursor: pointer;
    font-weight: 600;
  }
  .conflict pre {
    margin: 0.5rem 0 0;
    max-height: 16rem;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .save-state.alert {
    color: var(--danger);
    font-weight: 600;
  }
  .kind {
    field-sizing: content;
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
  .body {
    cursor: text;
  }
  .edit {
    margin-top: 1rem;
    margin-left: -0.5rem;
  }
  .edit kbd,
  .edit-bar kbd {
    font-size: 0.6875rem;
    background: transparent;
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

  /* Side panel: one column. Status, priority and tags above the text; review and details below. */
  .panel {
    padding: 0 1.25rem 3rem;
  }
  .panel header {
    margin-top: 0;
  }
  .panel .bar {
    position: sticky;
    top: 0;
    z-index: 2;
    margin: 0 -1.25rem;
    padding: 0.5rem 0.75rem 0.5rem 1.25rem;
    background: var(--surface);
  }
  .panel .title {
    font-size: 1.625rem;
  }
  .panel .layout {
    grid-template-columns: 1fr;
    gap: 1rem;
  }
  .panel .side {
    display: contents;
  }
  .panel .status,
  .panel .priority,
  .panel .tags {
    order: -1;
  }
  .panel .status,
  .panel .priority,
  .panel .tags {
    display: grid;
    grid-template-columns: 4.5rem 1fr;
    align-items: center;
    gap: 0;
  }
  .panel .status .segmented {
    grid-template-columns: repeat(4, 1fr);
  }
  .panel .segmented button {
    border-bottom: 0;
    border-right: 1px solid var(--rule);
  }
  .panel .segmented button:last-child {
    border-right: 0;
  }
  .panel .priority {
    justify-items: start;
  }
  .panel .review {
    border-top: 1px solid var(--rule);
    padding-top: 1rem;
  }
  .panel .connections {
    margin-top: 1.5rem;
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
