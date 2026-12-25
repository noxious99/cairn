<script lang="ts">
  // Shown while the server is starting up (free plans sleep when idle), so a
  // wait reads as "waking", not as a hang. Goes away when the server answers.
  import { net } from './state.svelte';
  import { status } from './store';

  // Nothing on this device yet, and no answer: say why the page is empty.
  const stuck = $derived((net.offline || net.oldServer) && !status.synced);
</script>

{#if net.oldServer}
  <div class="wake" role="status">
    <p>
      <strong>The server is older than this app.</strong>
      <span class="muted">It can't sync until the new server is running. What you save is kept on this device until then.</span>
    </p>
  </div>
{:else if stuck && !net.waking}
  <div class="wake" role="status">
    <p>
      <strong>Can't reach the server.</strong>
      <span class="muted">Your notes haven't been copied to this device yet. What you save now is kept here and sent later.</span>
    </p>
  </div>
{:else if net.waking}
  <div class="wake" role="status">
    <span class="bar" aria-hidden="true"><span></span></span>
    <p>
      <strong>Waking the server.</strong>
      <span class="muted">It sleeps when nobody has used it for a while and takes about a minute to start. Anything you save now is kept on this device and sent when it's up.</span>
    </p>
  </div>
{/if}

<style>
  .wake {
    position: relative;
    margin: 0 0 1rem;
    padding: 0.7rem 1rem 0.6rem;
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    background: var(--surface);
    overflow: hidden;
    max-width: 52rem;
  }
  .bar {
    position: absolute;
    inset: 0 0 auto;
    height: 3px;
    background: var(--sunk);
    overflow: hidden;
  }
  .bar span {
    position: absolute;
    inset: 0;
    width: 40%;
    background: var(--accent);
    animation: slide 1.6s ease-in-out infinite;
  }
  @keyframes slide {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(250%);
    }
  }
  p {
    margin: 0;
    font-size: 0.875rem;
  }
</style>
