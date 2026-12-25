<script lang="ts">
  import NoteSkeleton from '../lib/NoteSkeleton.svelte';
  // Notes due today, one at a time. Keys: d done, s snooze, k keep, a archive, x delete, o open, n skip.
  import type { Hit, NoteDto, Status } from '../lib/api';
  import { age, renderMarkdown, shortDate } from '../lib/format';
  import Icon from '../lib/Icon.svelte';
  import { fail, go, toast, trashNote } from '../lib/state.svelte';
  import { store } from '../lib/store';
  import { tip } from '../lib/tip';

  let due = $state<Hit[]>([]);
  let index = $state(0);
  let note = $state<NoteDto | null>(null);
  let loaded = $state(false);
  let busy = $state(false);

  const current = $derived(due[index]);
  const stale = $derived(
    current && current.status === 'inbox' && Date.now() - Date.parse(current.updated) > 30 * 86400_000,
  );

  $effect(() => {
    store
      .review(50)
      .then((d) => (due = d))
      .catch(fail)
      .finally(() => (loaded = true));
  });

  $effect(() => {
    const hit = current;
    note = null;
    if (hit) store.get(hit.id).then((n) => (note = n), fail);
  });

  async function act(work: () => Promise<unknown>, message?: string) {
    if (busy || !current) return;
    busy = true;
    try {
      await work();
      if (message) toast(message);
      index++;
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }

  const setStatus = (status: Status) => () => store.update(current.id, { status });

  function done() {
    void act(setStatus('done'));
  }
  function snooze() {
    void act(async () => {
      const n = await store.snooze(current.id);
      toast(`Comes back ${shortDate(n.meta.resurface!)}`);
    });
  }
  function keep() {
    void act(async () => {
      await store.update(current.id, { status: 'active' });
      await store.snooze(current.id);
    }, 'Kept');
  }
  function remove() {
    const { id, title } = current;
    void act(() => trashNote(id, title));
  }
  function archive() {
    void act(setStatus('archived'), 'Archived');
  }

  function keydown(e: KeyboardEvent) {
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement || e.ctrlKey || e.metaKey || e.altKey) return;
    const map: Record<string, () => void> = {
      d: done,
      s: snooze,
      k: keep,
      a: archive,
      x: remove,
      o: () => current && go(`#/note/${current.id}`),
      n: () => index++,
    };
    const f = map[e.key];
    if (f && current) {
      e.preventDefault();
      f();
    }
  }
</script>

<svelte:window onkeydown={keydown} />

<section class="view">
  <header class="head">
    <h1>Review</h1>
    {#if current}<span class="muted">{index + 1} of {due.length}</span>{/if}
  </header>

  {#if !loaded}
    <NoteSkeleton />
  {:else if !current}
    <p class="empty">
      {due.length ? 'That was everything due today.' : 'Nothing to review today.'}
      Notes you save come back here after 3 days, then 7, 21 and 60 if you snooze them.
    </p>
  {:else}
    <div class="card">
      <div class="top">
        <span class="blaze {current.kind}"></span>
        <a class="title" href="#/note/{current.id}">{current.title}</a>
      </div>
      <p class="muted small">
        Saved {age(current.created)} ago{#if current.source_domain}, from {current.source_domain}{/if}
        {#if stale}<strong class="stale">. Untouched for a month: act on it or archive it.</strong>{/if}
      </p>
      {#if note}
        <div class="markdown body">{@html renderMarkdown(note.body, note.links)}</div>
      {/if}
    </div>

    <div class="actions">
      <button class="btn primary" onclick={done} disabled={busy}>Done <kbd>d</kbd></button>
      <button class="btn" onclick={snooze} disabled={busy}>Snooze <kbd>s</kbd></button>
      <button class="btn" onclick={keep} disabled={busy} title="Out of the inbox, back for review later">Keep <kbd>k</kbd></button>
      <button class="btn" onclick={archive} disabled={busy}>Archive <kbd>a</kbd></button>
      <a class="btn quiet" href="#/note/{current.id}">Open <kbd>o</kbd></a>
      <button class="btn quiet" onclick={() => index++}>Skip <kbd>n</kbd></button>
      <button class="icon-btn danger trash" use:tip={{ label: 'Move to trash', key: 'x' }} onclick={remove} disabled={busy}><Icon name="trash" /></button>
    </div>
  {/if}
</section>

<style>
  .head {
    display: flex;
    align-items: baseline;
    gap: 0.6rem;
    margin: 0.5rem 0 1rem;
  }
  .card {
    max-width: var(--measure);
    background: var(--surface);
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    padding: 1.25rem 1.5rem;
  }
  .top {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }
  .title {
    font-size: 1.5rem;
    font-weight: 800;
    color: inherit;
    text-decoration: none;
    line-height: 1.2;
  }
  .stale {
    color: var(--danger);
    font-weight: 600;
  }
  .body {
    max-height: 50vh;
    overflow: auto;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    margin-top: 1rem;
  }
  .actions .trash {
    margin-left: auto;
  }
  .actions kbd {
    font-size: 0.6875rem;
    background: transparent;
  }
  @media (max-width: 640px) {
    .actions .trash {
    margin-left: auto;
  }
  .actions kbd {
      display: none;
    }
    .card {
      padding: 1rem;
    }
  }
</style>
