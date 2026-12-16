<script lang="ts">
  import { dismiss, toasts } from './state.svelte';
</script>

<div class="toasts" aria-live="polite">
  {#each toasts as t (t.id)}
    <div class="toast" class:error={t.error} role={t.error ? 'alert' : 'status'}>
      <span>{t.text}</span>
      {#if t.action}
        <button
          class="btn quiet"
          onclick={() => {
            t.action?.run();
            dismiss(t.id);
          }}>{t.action.label}</button
        >
      {/if}
      <button class="close" aria-label="Dismiss" onclick={() => dismiss(t.id)}>×</button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    left: 50%;
    bottom: calc(1rem + env(safe-area-inset-bottom));
    transform: translateX(-50%);
    display: grid;
    gap: 0.5rem;
    z-index: 50;
    width: min(28rem, calc(100vw - 2rem));
  }
  .toast {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    background: var(--ink);
    color: var(--page);
    border-radius: var(--radius);
    padding: 0.55rem 0.5rem 0.45rem 0.9rem;
    font-size: 0.9375rem;
    animation: rise 160ms ease-out;
  }
  .toast span {
    flex: 1;
  }
  .toast.error {
    background: var(--danger);
    color: #fff;
  }
  .toast .btn {
    color: inherit;
    text-decoration: underline;
  }
  .toast .btn:hover {
    background: transparent;
  }
  .close {
    border: 0;
    background: transparent;
    color: inherit;
    opacity: 0.7;
    font-size: 1.25rem;
    line-height: 1;
    cursor: pointer;
    padding: 0 0.3rem;
  }
  @keyframes rise {
    from {
      transform: translateY(0.5rem);
      opacity: 0;
    }
  }
  @media (max-width: 640px) {
    .toasts {
      bottom: calc(4.5rem + env(safe-area-inset-bottom));
    }
  }
</style>
