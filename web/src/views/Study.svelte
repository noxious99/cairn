<script lang="ts">
  // Study: things you wanted to look at again, by subject, and under each by the
  // page or document they came from.
  import type { Point } from '../lib/api';
  import PointBox from '../lib/PointBox.svelte';
  import PointRow from '../lib/PointRow.svelte';
  import Skeleton from '../lib/Skeleton.svelte';
  import { counts, fail, go, route } from '../lib/state.svelte';
  import { store } from '../lib/store';

  let points = $state.raw<Point[] | null>(null);
  $effect(() => {
    void counts.version;
    store.points().then((p) => (points = p), fail);
  });

  // `?s=physics` shows one subject, `?s=` the points without one.
  const picked = $derived(route.query.get('s'));
  const open = $derived(points?.filter((p) => p.status === 'open') ?? []);
  const has = (p: Point) => picked === null || (p.subject ?? '') === picked;
  const shown = $derived(open.filter(has));
  const ready = $derived(shown.filter((p) => p.ready).length);
  const done = $derived(points?.filter((p) => p.status === 'done' && has(p)) ?? []);

  const tabs = $derived.by(() => {
    const bySubject = new Map<string, number>();
    for (const p of open) bySubject.set(p.subject ?? '', (bySubject.get(p.subject ?? '') ?? 0) + 1);
    // A subject just finished stays while you're on it.
    if (picked !== null && !bySubject.has(picked)) bySubject.set(picked, 0);
    const none = bySubject.get('');
    bySubject.delete('');
    const list = [...bySubject].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
    return none === undefined ? list : [...list, ['', none] as [string, number]];
  });

  type Group = { key: string; place: string | null; points: Point[] };
  const groups = $derived.by(() => {
    const out = new Map<string, Group>();
    for (const p of shown) {
      const key = p.key ?? '';
      if (!out.has(key)) out.set(key, { key, place: p.place ?? null, points: [] });
      out.get(key)!.points.push(p);
    }
    // Ready ones first; those coming back later after them.
    for (const g of out.values()) g.points.sort((a, b) => Number(b.ready) - Number(a.ready));
    return [...out.values()];
  });

  const href = (s: string | null) => (s === null ? '#/study' : `#/study?s=${encodeURIComponent(s)}`);
</script>

<section class="view study">
  <header class="head">
    <h1>Study</h1>
    {#if ready}
      <button class="btn primary" onclick={() => go(`#/study/now${picked === null ? '' : `?s=${encodeURIComponent(picked)}`}`)}>Study {ready} now</button>
    {/if}
  </header>

  <PointBox framed subject={picked === null ? undefined : picked || null} />

  {#if points === null}
    <Skeleton rows={6} label="Loading study points" />
  {:else if open.length === 0 && done.length === 0 && picked === null}
    <p class="empty">
      Save a line here whenever something needs another look: a term, a question, a step you didn't follow. In the desktop app,
      highlight it in any window and press <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>Space</kbd>. Points stay apart from your notes until you write the
      answer to one.
    </p>
  {:else}
    <nav class="tabs" aria-label="Subjects">
      <a href={href(null)} aria-current={picked === null ? 'true' : undefined}>All <span>{open.length}</span></a>
      {#each tabs as [subject, n] (subject)}
        <a href={href(subject)} class:none={!subject} aria-current={picked === subject ? 'true' : undefined}>{subject || 'No subject'} <span>{n}</span></a>
      {/each}
    </nav>

    {#each groups as g (g.key)}
      <section class="group">
        <h2>{g.place ?? 'Written here'}</h2>
        <ul class="list">
          {#each g.points as point (point.id)}<PointRow {point} />{/each}
        </ul>
      </section>
    {:else}
      <p class="empty">Nothing left to study{picked ? ` in ${picked}` : ''}.</p>
    {/each}

    {#if done.length}
      <details>
        <summary>Understood <span class="muted">{done.length}</span></summary>
        <ul class="list">
          {#each done.slice(0, 100) as point (point.id)}<PointRow {point} />{/each}
        </ul>
      </details>
    {/if}
  {/if}
</section>

<style>
  .study {
    display: grid;
    gap: 1rem;
  }
  .study :global(.list) {
    max-width: none;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    margin-top: 0.5rem;
  }
  .tabs {
    display: flex;
    gap: 0.25rem;
    overflow-x: auto;
    border-bottom: 1px solid var(--rule);
  }
  .tabs a {
    flex: none;
    padding: 0.4rem 0.7rem 0.3rem;
    border-bottom: 3px solid transparent;
    color: var(--muted);
    font-weight: 600;
    text-decoration: none;
  }
  .tabs a span {
    font-family: var(--display);
    font-size: 1.05rem;
  }
  .tabs a:hover {
    color: var(--ink);
  }
  .tabs a[aria-current] {
    color: var(--ink);
    border-color: var(--accent);
  }
  .tabs .none {
    font-style: italic;
    font-weight: 500;
  }
  .group h2 {
    margin-bottom: 0.3rem;
    font-family: var(--font);
    font-size: 0.9375rem;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  summary {
    cursor: pointer;
    font-weight: 700;
    margin-bottom: 0.4rem;
  }
</style>
