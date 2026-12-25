<script lang="ts">
  // One study point in a list.
  import type { Point } from './api';
  import { shortDate } from './format';
  import Icon from './Icon.svelte';
  import { gotIt, move, remove, reopen } from './points';
  import { fail } from './state.svelte';
  import { store } from './store';
  import SubjectPicker from './SubjectPicker.svelte';
  import { tip } from './tip';

  let { point }: { point: Point } = $props();

  let editing = $state(false);
  let draft = $state('');
  const act = (f: (p: Point) => Promise<unknown>) => () => void f(point).catch(fail);

  function edit() {
    draft = point.text;
    editing = true;
  }
  function save() {
    if (!editing) return;
    editing = false;
    // Without words there must at least be a highlight to go by.
    if (draft.trim() === point.text || (!draft.trim() && !point.quote)) return;
    void store.editPoint(point.id, { text: draft }).catch(fail);
  }
</script>

<li class="row" class:later={point.status === 'open' && !point.ready} class:done={point.status === 'done'}>
  {#if point.status === 'open'}
    <button class="tick" use:tip={{ label: 'Got it' }} aria-label="Got it: {point.label}" onclick={act(gotIt)}><Icon name="check" size="0.95rem" /></button>
  {:else}
    <button class="tick on" use:tip={{ label: 'Study it again' }} aria-label="Study it again: {point.label}" onclick={act(reopen)}><Icon name="check" size="0.95rem" /></button>
  {/if}
  <div class="what">
    {#if editing}
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="field"
        bind:value={draft}
        autofocus
        aria-label="Study point"
        onkeydown={(e) => {
          e.stopPropagation();
          if (e.key === 'Enter') save();
          if (e.key === 'Escape') editing = false;
        }}
        onblur={save}
      />
    {:else}
      <button class="text" title="Click to edit" onclick={edit}>{point.text || point.label}</button>
    {/if}
    {#if point.quote && point.text}<p class="quote small">{point.quote}</p>{/if}
    <p class="meta small muted">
      <SubjectPicker subject={point.subject} onpick={(s) => void move(point, s).catch(fail)} />
      {#if point.status === 'open' && !point.ready && point.due}<span>back {shortDate(point.due)}</span>{/if}
      {#if point.note_id}<a href="#/note/{point.note_id}">Your answer</a>{/if}
      {#if point.url}<a href={point.url} target="_blank" rel="noopener noreferrer">Open the page</a>{/if}
    </p>
  </div>
  <button class="icon-btn danger" use:tip={{ label: 'Delete' }} aria-label="Delete: {point.label}" onclick={act(remove)}><Icon name="trash" /></button>
</li>

<style>
  .row {
    display: flex;
    align-items: flex-start;
    gap: 0.75rem;
    padding: 0.6rem 0.25rem 0.55rem;
    border-bottom: 1px solid var(--rule);
  }
  .tick {
    flex: none;
    display: grid;
    place-items: center;
    width: 1.5rem;
    height: 1.5rem;
    margin-top: 0.05rem;
    padding: 0;
    border: 1.5px solid var(--muted);
    border-radius: 50%;
    background: transparent;
    color: transparent;
    cursor: pointer;
  }
  .tick:hover {
    color: var(--ok);
    border-color: var(--ok);
  }
  .tick.on {
    background: var(--ok);
    border-color: var(--ok);
    color: var(--page);
  }
  .what {
    flex: 1;
    min-width: 0;
    display: grid;
    gap: 0.25rem;
  }
  .text {
    border: 0;
    background: transparent;
    padding: 0;
    text-align: left;
    font-weight: 600;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    cursor: text;
  }
  .later .text,
  .done .text {
    color: var(--muted);
    font-weight: 500;
  }
  .quote {
    margin: 0;
    padding-left: 0.6rem;
    border-left: 3px solid var(--rule);
    color: var(--muted);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.3rem 0.75rem;
    margin: 0;
  }
  .meta a {
    color: var(--muted);
  }
</style>
