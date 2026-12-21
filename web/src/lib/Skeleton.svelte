<script lang="ts">
  // Placeholder rows while a list loads, so the page keeps its shape.
  let { rows = 4, label = 'Loading' }: { rows?: number; label?: string } = $props();
</script>

<div class="skeleton" role="status" aria-label={label}>
  {#each { length: rows } as _, i (i)}
    <div class="row">
      <span class="dot"></span>
      <span class="lines">
        <span class="line" style:width="{[72, 55, 64, 48][i % 4]}%"></span>
        <span class="line short"></span>
      </span>
    </div>
  {/each}
</div>

<style>
  .row {
    display: flex;
    gap: 0.75rem;
    padding: 0.85rem 0.75rem;
    border-bottom: 1px solid var(--rule);
  }
  .dot {
    width: 1.1rem;
    height: 1.1rem;
    border-radius: 50%;
  }
  .lines {
    flex: 1;
    display: grid;
    gap: 0.45rem;
  }
  .line {
    height: 0.8rem;
    border-radius: var(--radius);
  }
  .line.short {
    width: 30%;
    height: 0.6rem;
  }
  .dot,
  .line {
    background: linear-gradient(90deg, var(--sunk) 0%, var(--rule) 50%, var(--sunk) 100%);
    background-size: 200% 100%;
    animation: shimmer 1.4s ease-in-out infinite;
  }
  @keyframes shimmer {
    from {
      background-position: 100% 0;
    }
    to {
      background-position: -100% 0;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .dot,
    .line {
      animation: none;
    }
  }
</style>
