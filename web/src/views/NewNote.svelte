<script lang="ts">
  // Full-page capture: the phone's + button, the Android share target, and
  // "create it" from an unwritten [[link]]. What's shared can become a note, a
  // study point, or go on the Shelf.
  import Capture from '../lib/Capture.svelte';
  import PointBox from '../lib/PointBox.svelte';
  import { splitLink } from '../lib/shelf.svelte';
  import { go, route, toast } from '../lib/state.svelte';

  const shared = location.pathname === '/share';
  const q = route.query;
  const text = q.get('text') ?? '';
  const url = q.get('url') ?? '';
  const title = q.get('title') ?? '';
  let as = $state<'note' | 'point'>(q.get('as') === 'point' ? 'point' : 'note');

  // For a point, what was shared is what was highlighted, and where.
  const part = url ? { url, text, title: undefined } : splitLink(text);
  const quote = [part.title, part.text].filter(Boolean).join('\n') || undefined;
  const leave = () => (history.length > 1 && !shared ? history.back() : go('#/inbox'));
</script>

<section class="view">
  <h1 class="head">{shared ? 'Save to Cairn' : as === 'point' ? 'Study point' : 'New note'}</h1>
  <div class="as" role="radiogroup" aria-label="Save as">
    <button role="radio" aria-checked={as === 'note'} onclick={() => (as = 'note')}>Note</button>
    <button role="radio" aria-checked={as === 'point'} onclick={() => (as = 'point')}>Study point</button>
  </div>
  {#if as === 'point'}
    <PointBox
      {quote}
      source={title || undefined}
      url={part.url}
      autofocus
      framed
      onsaved={(subject) => {
        toast(subject ? `Saved to study under #${subject}` : 'Saved to study');
        if (shared) go('#/study');
      }}
      oncancel={leave}
    />
    <p class="muted small">Something to look at again later. It waits on the Study page, apart from your notes.</p>
  {:else}
    <Capture
      {text}
      {url}
      {title}
      source={shared ? 'phone' : undefined}
      autofocus
      compact
      shelf={shared}
      onsaved={(n) => go(`#/note/${n.id}`)}
      onshelved={() => go('#/shelf')}
      oncancel={leave}
    />
  {/if}
</section>

<style>
  .head {
    margin: 0.5rem 0 1rem;
  }
  .as {
    display: inline-flex;
    margin-bottom: 0.75rem;
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .as button {
    border: 0;
    background: var(--surface);
    color: var(--muted);
    padding: 0.4rem 0.9rem 0.3rem;
    font-size: 0.875rem;
    font-weight: 600;
    cursor: pointer;
  }
  .as button[aria-checked='true'] {
    background: var(--ink);
    color: var(--page);
  }
</style>
