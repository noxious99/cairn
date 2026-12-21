<script lang="ts">
  // The loader for slow, whole-area loads (the graph): stones drop onto a pile,
  // then the pile clears and starts again. Says what's loading underneath.
  let { label = 'Loading' }: { label?: string } = $props();
</script>

<div class="loader" role="status">
  <svg viewBox="0 0 120 110" aria-hidden="true">
    <ellipse cx="60" cy="100" rx="46" ry="6" class="ground" />
    <g class="s s1"><ellipse cx="60" cy="90" rx="40" ry="11" class="shade" /><ellipse cx="60" cy="85" rx="40" ry="10" fill="var(--stone-1)" /></g>
    <g class="s s2"><ellipse cx="56" cy="68" rx="30" ry="9" class="shade" /><ellipse cx="56" cy="64" rx="30" ry="8" fill="var(--stone-2)" /></g>
    <g class="s s3"><ellipse cx="62" cy="49" rx="21" ry="7" class="shade" /><ellipse cx="62" cy="46" rx="21" ry="6.5" fill="var(--stone-3)" /></g>
    <g class="s s4"><rect x="58" y="20" width="8" height="18" rx="1.5" fill="var(--accent)" /></g>
  </svg>
  <p>{label}</p>
</div>

<style>
  .loader {
    display: grid;
    justify-items: center;
    gap: 0.5rem;
    padding: 3rem 1rem;
    color: var(--muted);
    font-weight: 600;
  }
  svg {
    width: 7.5rem;
  }
  p {
    margin: 0;
  }
  .ground {
    fill: var(--sunk);
  }
  .shade {
    fill: var(--stone-shade);
  }
  .s {
    animation: 2.6s ease-in infinite;
  }
  .s1 {
    animation-name: drop1;
  }
  .s2 {
    animation-name: drop2;
  }
  .s3 {
    animation-name: drop3;
  }
  .s4 {
    animation-name: drop4;
  }
  @keyframes drop1 {
    0%, 8% { transform: translateY(-40px); opacity: 0; }
    18%, 82% { transform: translateY(0); opacity: 1; }
    92%, 100% { opacity: 0; }
  }
  @keyframes drop2 {
    0%, 26% { transform: translateY(-40px); opacity: 0; }
    36%, 82% { transform: translateY(0); opacity: 1; }
    92%, 100% { opacity: 0; }
  }
  @keyframes drop3 {
    0%, 44% { transform: translateY(-40px); opacity: 0; }
    54%, 82% { transform: translateY(0); opacity: 1; }
    92%, 100% { opacity: 0; }
  }
  @keyframes drop4 {
    0%, 60% { transform: translateY(-30px); opacity: 0; }
    68%, 82% { transform: translateY(0); opacity: 1; }
    92%, 100% { opacity: 0; }
  }
  @media (prefers-reduced-motion: reduce) {
    .s {
      animation: none;
    }
  }
</style>
