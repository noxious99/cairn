<script lang="ts">
  // Search (best match first) and "All notes" (newest first), with kind and status filters.
  import { KINDS, STATUSES, api, type Hit, type Kind, type Status } from '../lib/api';
  import NoteRow from '../lib/NoteRow.svelte';
  import Skeleton from '../lib/Skeleton.svelte';
  import { counts, fail, net, route } from '../lib/state.svelte';

  let { all = false }: { all?: boolean } = $props();

  let kind = $state<Kind | null>(null);
  let status = $state<Status | null>(null);
  let hits = $state<Hit[]>([]);
  let loaded = $state(false);

  const text = $derived(all ? '' : (route.query.get('q') ?? ''));
  const query = $derived([text, kind ? `kind:${kind}` : '', status ? `is:${status}` : ''].filter(Boolean).join(' '));

  $effect(() => {
    void counts.version;
    const q = query;
    if (!all && !q.trim()) {
      hits = [];
      loaded = true;
      return;
    }
    const timer = setTimeout(() => {
      net.searching = true;
      api
        .search(q, all || !text.trim() ? 'recent' : 'score', 100)
        .then((h) => (hits = h))
        .catch(fail)
        .finally(() => {
          loaded = true;
          net.searching = false;
        });
    }, 120);
    return () => clearTimeout(timer);
  });

  const kindLabels: Record<Kind, string> = { note: 'Notes', snippet: 'Snippets', idea: 'Ideas', fix: 'Fixes', todo: 'To dos' };
</script>

<section class="view">
  <header class="head">
    <h1>{all ? 'All notes' : text ? `“${text}”` : 'Search'}</h1>
    {#if loaded && (all || text)}<span class="muted">{hits.length}{hits.length === 100 ? '+' : ''}</span>{/if}
  </header>

  <div class="filters" aria-label="Filters">
    <div class="group" role="group" aria-label="Kind">
      {#each KINDS as k (k)}
        <button class="chip" aria-pressed={kind === k} onclick={() => (kind = kind === k ? null : k)}>
          <span class="blaze {k}"></span>{kindLabels[k]}
        </button>
      {/each}
    </div>
    <div class="group" role="group" aria-label="Status">
      {#each STATUSES as s (s)}
        <button class="chip" aria-pressed={status === s} onclick={() => (status = status === s ? null : s)}>{s}</button>
      {/each}
    </div>
  </div>

  {#if !all && !text && !kind && !status}
    <div class="help">
      <p>Type in the search box above. Words match the start of words, so <code>borr</code> finds “borrow”.</p>
      <dl>
        <dt><code>"exact phrase"</code></dt><dd>words in that order</dd>
        <dt><code>-word</code></dt><dd>leave out notes with it</dd>
        <dt><code>#rust</code></dt><dd>with the topic rust, or #rust in the text</dd>
        <dt><code>group:languages</code></dt><dd>with any topic in that group</dd>
        <dt><code>kind:fix</code></dt><dd>note, snippet, idea, fix or todo</dd>
        <dt><code>is:inbox</code></dt><dd>inbox, active, done, archived, or due</dd>
        <dt><code>from:docs.rs</code></dt><dd>saved from that site, or from:phone, from:terminal</dd>
        <dt><code>repo:my-api</code></dt><dd>saved inside that git repo</dd>
        <dt><code>p:2</code></dt><dd>priority 2 or higher</dd>
        <dt><code>after:2026-11-01</code></dt><dd>also <code>before:</code></dd>
      </dl>
    </div>
  {:else if !loaded}
    <Skeleton rows={6} label="Searching" />
  {:else if hits.length === 0}
    <p class="empty">No notes match. Try fewer words, or remove a filter.</p>
  {:else}
    <ul class="list">
      {#each hits as hit, i (hit.id)}
        <NoteRow
          bind:hit={hits[i]}
          triage
          keeps={(h) => (!status || h.status === status) && (!kind || h.kind === kind)}
          onremove={(h) => (hits = hits.filter((x) => x.id !== h.id))}
        />
      {/each}
    </ul>
  {/if}
</section>

<style>
  .head {
    display: flex;
    align-items: baseline;
    gap: 0.6rem;
    margin: 0.5rem 0 0.75rem;
  }
  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1.25rem;
    margin-bottom: 0.75rem;
  }
  .group {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    border: 1px solid var(--rule);
    background: transparent;
    border-radius: var(--radius);
    padding: 0.2rem 0.55rem 0.1rem;
    font-size: 0.8125rem;
    font-weight: 600;
    color: var(--muted);
    cursor: pointer;
  }
  .chip .blaze {
    width: 0.35rem;
    height: 0.8rem;
  }
  .chip[aria-pressed='true'] {
    background: var(--ink);
    border-color: var(--ink);
    color: var(--page);
  }
  .help {
    max-width: var(--measure);
    color: var(--muted);
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.35rem 1.25rem;
  }
  dt {
    color: var(--ink);
  }
  dd {
    margin: 0;
  }
</style>
