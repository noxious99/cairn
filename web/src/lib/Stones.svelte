<script lang="ts">
  // Priority as a cairn: 0-3 stones stacked. Click a stone to set the priority;
  // click the top stone again to take it off.
  let { level = 0, onset }: { level?: number; onset?: (p: number) => void } = $props();

  const stones = [
    { n: 1, cx: 12, cy: 19, rx: 9, ry: 3.4 },
    { n: 2, cx: 11.4, cy: 12.9, rx: 6.6, ry: 2.9 },
    { n: 3, cx: 12.6, cy: 7.4, rx: 4.2, ry: 2.4 },
  ];

  function set(n: number) {
    onset?.(n === level ? n - 1 : n);
  }
</script>

{#if onset}
  <span class="stones interactive" role="group" aria-label="Priority {level} of 3">
    <svg viewBox="0 0 24 24" aria-hidden="true">
      {#each stones as s (s.n)}
        <ellipse class:on={s.n <= level} cx={s.cx} cy={s.cy} rx={s.rx} ry={s.ry} />
      {/each}
    </svg>
    {#each stones as s (s.n)}
      <button
        type="button"
        class="hit n{s.n}"
        aria-label="Priority {s.n}"
        aria-pressed={s.n <= level}
        onclick={() => set(s.n)}
      ></button>
    {/each}
  </span>
{:else if level > 0}
  <svg class="stones" viewBox="0 0 24 24" role="img" aria-label="Priority {level} of 3">
    {#each stones as s (s.n)}
      <ellipse class:on={s.n <= level} cx={s.cx} cy={s.cy} rx={s.rx} ry={s.ry} />
    {/each}
  </svg>
{/if}

<style>
  .stones {
    width: 1.5rem;
    height: 1.5rem;
    flex: none;
    position: relative;
    display: inline-block;
  }
  svg {
    width: 100%;
    height: 100%;
    display: block;
  }
  ellipse {
    fill: none;
    stroke: var(--stone);
    stroke-width: 1.2;
  }
  ellipse.on {
    fill: var(--stone-on);
    stroke: var(--stone-on);
  }
  .interactive {
    width: 2.25rem;
    height: 2.25rem;
  }
  .hit {
    position: absolute;
    left: 10%;
    right: 10%;
    border: 0;
    background: transparent;
    padding: 0;
    cursor: pointer;
    border-radius: 50%;
  }
  .hit.n1 {
    bottom: 3%;
    height: 32%;
  }
  .hit.n2 {
    bottom: 35%;
    height: 25%;
    left: 20%;
    right: 20%;
  }
  .hit.n3 {
    top: 14%;
    height: 24%;
    left: 30%;
    right: 30%;
  }
  .interactive:hover ellipse:not(.on) {
    stroke: var(--muted);
  }
</style>
