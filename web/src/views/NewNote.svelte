<script lang="ts">
  // Full-page capture: the phone's + button, the Android share target (which can
  // also put what was shared on the Shelf), and "create it" from an unwritten [[link]].
  import Capture from '../lib/Capture.svelte';
  import { go, route } from '../lib/state.svelte';

  const shared = location.pathname === '/share';
  const q = route.query;
</script>

<section class="view">
  <h1 class="head">{shared ? 'Save to Cairn' : 'New note'}</h1>
  <Capture
    text={q.get('text') ?? ''}
    url={q.get('url') ?? ''}
    title={q.get('title') ?? ''}
    source={shared ? 'phone' : undefined}
    autofocus
    compact
    shelf={shared}
    onsaved={(r) => go(r === 'queued' ? '#/inbox' : `#/note/${r.id}`)}
    onshelved={() => go('#/shelf')}
    oncancel={() => (history.length > 1 && !shared ? history.back() : go('#/inbox'))}
  />
</section>

<style>
  .head {
    margin: 0.5rem 0 1rem;
  }
</style>
