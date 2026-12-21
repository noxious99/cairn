<script lang="ts">
  // The desktop app's quick-capture window (global hotkey): save a note, or put
  // it on the Shelf for another device. Either, or Esc, hides it.
  import Capture from '../lib/Capture.svelte';
  import { invoke } from '../lib/desktop';
  import { route } from '../lib/state.svelte';

  let key = $state(0);

  function hide() {
    void invoke('hide_quick');
    key++; // fresh, empty box next time
  }

  // The desktop app re-opens this page with new text each time; reset on change.
  const text = $derived(route.query.get('text') ?? '');
  const from = $derived(route.query.get('from') ?? '');
</script>

{#key key + text + from}
  <main class="quick">
    {#if from}<p class="from small muted">From {from}</p>{/if}
    <Capture {text} sourceTitle={from} selectText autofocus compact shelf source="manual" onsaved={hide} onshelved={hide} oncancel={hide} />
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
