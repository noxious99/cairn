<script lang="ts">
  // Study one point at a time. Keys: g got it, n not yet, w write the answer, s skip.
  import { untrack } from 'svelte';
  import type { Point } from '../lib/api';
  import { shortDate } from '../lib/format';
  import NoteSkeleton from '../lib/NoteSkeleton.svelte';
  import { gotIt } from '../lib/points';
  import { typingIn } from '../lib/shortcuts';
  import { fail, go, route, toast } from '../lib/state.svelte';
  import { store } from '../lib/store';

  const picked = untrack(() => route.query.get('s'));
  const list = picked === null ? '#/study' : `#/study?s=${encodeURIComponent(picked)}`;

  // The points to go through, fixed at the start so finishing one doesn't shuffle the rest.
  let points = $state.raw<Point[] | null>(null);
  let index = $state(0);
  let writing = $state(false);
  let answer = $state('');
  let busy = $state(false);
  const current = $derived(points?.[index]);

  $effect(() => {
    store.points().then((all) => (points ??= all.filter((p) => p.ready && (picked === null || (p.subject ?? '') === picked))), fail);
  });

  async function act(work: (p: Point) => Promise<unknown>) {
    if (!current || busy) return;
    busy = true;
    try {
      await work(current);
      next();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  function next() {
    index++;
    writing = false;
    answer = '';
  }

  const got = () => act(gotIt);
  const notYet = () =>
    act(async (p) => {
      await store.notYet(p.id);
      const due = (await store.points()).find((x) => x.id === p.id)?.due;
      if (due) toast(`Back ${shortDate(due)}`);
    });
  const save = () =>
    answer.trim() &&
    act(async (p) => {
      const id = await store.answer(p.id, answer);
      toast('Saved as a note', { action: { label: 'Open', run: () => go(`#/note/${id}`) } });
    });

  function keydown(e: KeyboardEvent) {
    if (typingIn(e.target) || e.ctrlKey || e.metaKey || e.altKey || !current) return;
    const keys: Record<string, () => unknown> = { g: got, n: notYet, w: () => (writing = true), s: next, Escape: () => go(list) };
    if (!keys[e.key]) return;
    e.preventDefault();
    void keys[e.key]();
  }
</script>

<svelte:window onkeydown={keydown} />

<section class="view now">
  <header class="head">
    <h1>Study{picked ? ` ${picked}` : ''}</h1>
    {#if current}<span class="muted">{index + 1} of {points!.length}</span>{/if}
    <a class="btn quiet" href={list}>Back to the list</a>
  </header>

  {#if points === null}
    <NoteSkeleton />
  {:else if !current}
    <p class="empty">{points.length ? "That's all of them for now." : 'Nothing to study now.'} Points you marked “not yet” come back tomorrow, then after 3, 7 and 21 days.</p>
  {:else}
    <article class="card">
      <p class="small muted">
        {#if current.subject}#{current.subject}{/if}
        {#if current.place}<span>{current.place}</span>{/if}
        {#if current.url}<a href={current.url} target="_blank" rel="noopener noreferrer">Open the page</a>{/if}
      </p>
      {#if current.text}<p class="text">{current.text}</p>{/if}
      {#if current.quote}<blockquote class:alone={!current.text}>{current.quote}</blockquote>{/if}
      {#if writing}
        <!-- svelte-ignore a11y_autofocus -->
        <textarea
          class="field"
          bind:value={answer}
          autofocus
          rows="6"
          placeholder="Explain it in your own words"
          aria-label="Your answer"
          onkeydown={(e) => {
            if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) void save();
            if (e.key === 'Escape' && !answer.trim()) {
              e.stopPropagation();
              writing = false;
            }
          }}
        ></textarea>
      {/if}
    </article>
    <div class="actions">
      {#if writing}
        <button class="btn primary" onclick={save} disabled={busy || !answer.trim()}>Save as a note <kbd>Ctrl ↵</kbd></button>
        <button class="btn quiet" onclick={() => (writing = false)}>Not now</button>
      {:else}
        <button class="btn primary" onclick={got} disabled={busy}>Got it <kbd>g</kbd></button>
        <button class="btn" onclick={notYet} disabled={busy}>Not yet <kbd>n</kbd></button>
        <button class="btn" onclick={() => (writing = true)}>Write the answer <kbd>w</kbd></button>
        <button class="btn quiet" onclick={next}>Skip <kbd>s</kbd></button>
      {/if}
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
  .head .btn {
    margin-left: auto;
  }
  .card {
    display: grid;
    gap: 0.75rem;
    max-width: var(--measure);
    padding: 1.25rem 1.5rem;
    background: var(--surface);
    border: 1px solid var(--rule);
    border-radius: var(--radius);
  }
  .card p {
    margin: 0;
  }
  .card .small {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 0.9rem;
  }
  .text {
    font-size: 1.5rem;
    font-weight: 700;
    line-height: 1.3;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  blockquote {
    margin: 0;
    padding-left: 0.9rem;
    border-left: 3px solid var(--rule);
    color: var(--muted);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 40vh;
    overflow: auto;
  }
  blockquote.alone {
    color: var(--ink);
    font-size: 1.125rem;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    margin-top: 1rem;
  }
  .actions kbd {
    font-size: 0.6875rem;
    background: transparent;
    border-color: currentColor;
  }
  @media (max-width: 640px) {
    .card {
      padding: 1rem;
    }
    .actions kbd {
      display: none;
    }
    .actions .btn {
      flex: 1;
      justify-content: center;
      padding-block: 0.6em 0.5em;
    }
  }
</style>
