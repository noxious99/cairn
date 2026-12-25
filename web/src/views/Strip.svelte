<script lang="ts">
  // The desktop app's one-line bar (Ctrl+Shift+Space): type what to study later,
  // Enter saves it and gives the keyboard back to the window you were in. Tab
  // carries on in the full capture window. A line you left unfinished is still
  // there next time; Esc throws it away.
  import { tick, untrack } from 'svelte';
  import { invoke } from '../lib/desktop';
  import PointBox from '../lib/PointBox.svelte';
  import { route } from '../lib/state.svelte';
  import { store } from '../lib/store';

  let text = $state('');
  let quote = $state<string | undefined>();
  let source = $state<string | undefined>();
  let place = $state('');
  let bar: HTMLElement;
  let box: PointBox;

  // The desktop app changes the address each time it opens the bar.
  $effect(() => {
    const q = route.query;
    untrack(() => {
      const highlighted = q.get('quote') || undefined;
      if (!text.trim()) {
        quote = highlighted;
        source = q.get('from') || undefined;
      } else if (highlighted && !quote) {
        // Half a line typed, then something highlighted for it.
        quote = highlighted;
        source = q.get('from') || source;
      }
      void tick().then(() => box?.focus());
    });
  });

  $effect(() => {
    const title = source;
    place = '';
    if (title) store.place(title).then((p) => title === source && (place = p), () => {});
  });

  // The window is as tall as what's in it.
  $effect(() => {
    const watch = new ResizeObserver(() => void invoke('size_strip', { height: Math.ceil(bar.getBoundingClientRect().height) }));
    watch.observe(bar);
    return () => watch.disconnect();
  });

  function hide() {
    text = '';
    quote = undefined;
    void invoke('hide_strip');
  }

  function expand(draft: { text: string; quote?: string; subject: string | null }) {
    const quoted = draft.quote ? draft.quote.split('\n').map((l) => `> ${l}`).join('\n') + '\n\n' : '';
    void invoke('expand_strip', { text: quoted + draft.text, from: source ?? '', subject: draft.subject ?? '' });
    text = '';
    quote = undefined;
  }
</script>

<main class="strip" bind:this={bar}>
  <PointBox bind:this={box} bind:text bind:quote {source} autofocus placeholder="Study later…" onsaved={hide} oncancel={hide} onexpand={expand} />
  <p class="hints"><span>{place ? `From ${place}` : ''}</span><span><kbd>Enter</kbd> save</span><span><kbd>#</kbd> subject</span><span><kbd>Tab</kbd> full note</span></p>
</main>

<style>
  :global(body:has(.strip)) {
    background: var(--surface);
    overflow: hidden;
  }
  .strip {
    display: grid;
    gap: 0.35rem;
    padding: 0.7rem 0.9rem 0.5rem;
    border: 1px solid var(--rule);
    border-top: 3px solid var(--accent);
  }
  .hints {
    display: flex;
    gap: 0.9rem;
    margin: 0;
    font-size: 0.75rem;
    color: var(--muted);
    white-space: nowrap;
  }
  .hints span:first-child {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .hints kbd {
    background: transparent;
    font-size: 0.6875rem;
  }
</style>
