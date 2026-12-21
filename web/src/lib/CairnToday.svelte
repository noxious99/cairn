<script lang="ts">
  // Today's cairn: one stone for each note sorted or reviewed since midnight,
  // stacked smaller as it grows, with a dashed outline where the next one goes.
  let { sorted = 0, reviewed = 0, loading = false }: { sorted?: number; reviewed?: number; loading?: boolean } = $props();

  /** More than this many and the cairn would be pebbles; the words carry the rest. */
  const MAX = 6;
  const fills = ['var(--stone-1)', 'var(--stone-2)', 'var(--stone-3)'];

  const total = $derived(sorted + reviewed);
  const stones = $derived.by(() => {
    const out: { cx: number; cy: number; rx: number; ry: number; fill: string }[] = [];
    let y = 168;
    for (let i = 0; i < Math.min(total, MAX); i++) {
      const rx = 70 * 0.82 ** i;
      const ry = Math.max(5, rx * 0.25);
      y -= ry * 2.1;
      out.push({ cx: 100 + (i % 2 ? -5 : 5) * (i ? 1 : 0), cy: y, rx, ry, fill: fills[i % 3] });
    }
    return out;
  });
  const next = $derived.by(() => {
    const top = stones.at(-1);
    const rx = 70 * 0.82 ** stones.length;
    const ry = Math.max(5, rx * 0.25);
    return { cx: 100, cy: (top?.cy ?? 168) - ry * 2.1, rx, ry };
  });

  const words = $derived(
    total === 0
      ? 'No stones yet. Sort a note in the inbox or review one, and it goes on the cairn.'
      : `${total} ${total === 1 ? 'stone' : 'stones'}: ${[
          sorted && `${sorted} sorted`,
          reviewed && `${reviewed} reviewed`,
        ]
          .filter(Boolean)
          .join(', ')}. The next note you sort or review goes on top.`,
  );
</script>

<section class="today" aria-busy={loading}>
  <svg viewBox="0 0 200 190" role="img" aria-label="Today's cairn: {total} stones">
    <ellipse cx="100" cy="176" rx="84" ry="8" class="ground" />
    {#each stones as s, i (i)}
      <ellipse cx={s.cx} cy={s.cy + s.ry * 0.45} rx={s.rx} ry={s.ry + 1} fill="var(--stone-shade)" />
      <ellipse cx={s.cx} cy={s.cy} rx={s.rx} ry={s.ry} fill={s.fill} />
    {/each}
    {#if total >= MAX}
      <!-- A full cairn gets its blaze. -->
      <rect x={next.cx - 4} y={next.cy - 14} width="8" height="18" rx="1.5" fill="var(--accent)" />
    {:else}
      <ellipse cx={next.cx} cy={next.cy} rx={next.rx} ry={next.ry} class="next" />
    {/if}
  </svg>
  <h2>Your cairn today</h2>
  <p class="small muted">{loading ? 'Counting today’s stones…' : words}</p>
</section>

<style>
  .today {
    display: grid;
    justify-items: center;
    gap: 0.35rem;
    text-align: center;
    padding: 1.1rem 1.1rem 1.2rem;
    border: 1px solid var(--rule);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }
  svg {
    width: 12.5rem;
    max-width: 100%;
    height: auto;
  }
  .ground {
    fill: var(--page);
  }
  .next {
    fill: none;
    stroke: var(--muted);
    stroke-width: 1.5;
    stroke-dasharray: 3 4;
  }
  h2 {
    font-size: 1.5rem;
  }
  p {
    margin: 0;
    max-width: 18rem;
  }
</style>
