<script lang="ts">
  // The desktop app's full capture window: Tab in the bar opens it with what was
  // typed so far. Saving, putting it on the Shelf or Esc hides it. Clicking
  // somewhere else hides it too, but keeps what's in it for next time.
  import { untrack } from 'svelte';
  import Capture from '../lib/Capture.svelte';
  import { invoke } from '../lib/desktop';
  import { route } from '../lib/state.svelte';

  type Start = { key: string; text: string; from: string; url: string; topics: string[] };
  let draft = '';
  let start = $state.raw<Start>({ key: '', text: '', from: '', url: '', topics: [] });

  // The desktop app changes the address each time it opens this window.
  $effect(() => {
    const q = route.query;
    untrack(() => {
      const text = q.get('text') ?? '';
      if (draft.trim() && !text) return; // carry on where you left off
      start = {
        key: q.get('n') ?? '',
        text: draft.trim() ? `${draft.trimEnd()}\n\n${text}` : text,
        from: q.get('from') ?? '',
        url: q.get('url') ?? '',
        topics: q.get('subject') ? [q.get('subject')!] : [],
      };
    });
  });

  function finished() {
    void invoke('hide_quick');
    draft = '';
    start = { ...start, key: `${start.key}+`, text: '', from: '', url: '', topics: [] };
  }
</script>

{#key start.key}
  <main class="quick">
    {#if start.from}<p class="from small muted">From {start.from}</p>{/if}
    <Capture
      text={start.text}
      url={start.url}
      topics={start.topics}
      sourceTitle={start.from}
      autofocus
      compact
      shelf
      source="manual"
      ondraft={(t) => (draft = t)}
      onsaved={finished}
      onshelved={finished}
      oncancel={finished}
    />
  </main>
{/key}

<style>
  .quick {
    padding: 0.75rem;
    display: grid;
    gap: 0.35rem;
  }
  .from {
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  :global(body:has(.quick)) {
    background: var(--surface);
  }
</style>
