<script lang="ts">
  // The note graph, drawn like a trail map: notes are markers in their kind's
  // blaze colour, and the tags, sites and repos they share are labelled places.
  // Point at a note to light it and its neighbours; click to open it beside the map.
  import { forceCollide, forceX, forceY } from 'd3-force-3d';
  import ForceGraph from 'force-graph';
  import { untrack } from 'svelte';
  import type { Graph, GraphNode, Kind } from '../lib/api';
  import { store } from '../lib/store';
  import CairnLoader from '../lib/CairnLoader.svelte';
  import Icon from '../lib/Icon.svelte';
  import { fail, go, peek, peeked } from '../lib/state.svelte';
  import { tip } from '../lib/tip';

  type N = GraphNode & { x?: number; y?: number };
  type L = { source: string | N; target: string | N; kind: Graph['edges'][number]['kind'] };
  type Hub = 'tag' | 'site' | 'repo' | 'missing';

  let host: HTMLDivElement;
  let data = $state<Graph | null>(null);
  let show = $state<Record<Hub, boolean>>({ tag: true, site: true, repo: false, missing: true });
  let graph: ForceGraph<N, L> | undefined;
  let autoFit = true; // follow size changes until you zoom yourself

  const kindLabels: Record<Kind, string> = { note: 'Note', snippet: 'Snippet', idea: 'Idea', fix: 'Fix', todo: 'To do' };
  const hubLabels: Record<Hub, string> = { tag: 'Tags', site: 'Sites', repo: 'Repos', missing: 'Unwritten links' };

  const noteCount = $derived(data?.nodes.filter((n) => n.kind === 'note').length ?? 0);
  const linkCount = $derived(data?.edges.filter((e) => e.kind === 'link').length ?? 0);

  $effect(() => {
    store.graph().then((g) => (data = g), fail);
  });

  // ------------------------------------------------------------- drawing state

  function palette() {
    const s = getComputedStyle(document.documentElement);
    const v = (name: string) => s.getPropertyValue(name).trim();
    return {
      note: v('--blaze-note'),
      snippet: v('--blaze-snippet'),
      idea: v('--blaze-idea'),
      fix: v('--blaze-fix'),
      todo: v('--blaze-todo'),
      ink: v('--ink'),
      muted: v('--muted'),
      rule: v('--rule'),
      ground: v('--surface'),
      accent: v('--accent'),
      font: v('--font'),
    };
  }
  let c = palette();

  let hovered: N | null = null;
  let selected: string | null = null;
  let lit = new Set<string>(); // the hovered note and its neighbours
  let fade = 0; // eases to 1 while pointing at a note, so the rest dims smoothly
  let placed: number[][] = []; // label boxes drawn this frame, so labels don't pile up
  const neighbours = new Map<string, Set<string>>();
  const known = new Map<string, N>(); // keeps positions when filters change

  const endId = (e: string | N) => (typeof e === 'string' ? e : e.id);
  const size = (n: N) =>
    n.kind === 'note' ? 3.5 + Math.sqrt(n.degree) * 1.4 + n.priority * 0.6 : 2.6 + Math.sqrt(n.degree) * 0.5;

  $effect(() => {
    selected = peeked();
  });

  /** Claim room for a label; false if it would sit on one already drawn this frame. */
  function room(x0: number, y0: number, x1: number, y1: number, force: boolean) {
    if (!force && placed.some((b) => x0 < b[2] && x1 > b[0] && y0 < b[3] && y1 > b[1])) return false;
    placed.push([x0, y0, x1, y1]);
    return true;
  }

  function drawNode(n: N, ctx: CanvasRenderingContext2D, scale: number) {
    const x = n.x ?? 0;
    const y = n.y ?? 0;
    const r = size(n);
    const on = !hovered || lit.has(n.id);
    ctx.globalAlpha = on ? 1 : 1 - 0.8 * fade;

    ctx.beginPath();
    if (n.kind === 'note') {
      ctx.arc(x, y, r, 0, 2 * Math.PI);
      ctx.fillStyle = c[n.note_kind ?? 'note'];
      ctx.fill();
      ctx.lineWidth = 1 / scale;
      ctx.strokeStyle = c.ink;
      ctx.globalAlpha *= 0.55;
      ctx.stroke();
      ctx.globalAlpha = on ? 1 : 1 - 0.8 * fade;
    } else if (n.kind === 'tag') {
      // A waypoint diamond.
      ctx.moveTo(x, y - r);
      ctx.lineTo(x + r, y);
      ctx.lineTo(x, y + r);
      ctx.lineTo(x - r, y);
      ctx.closePath();
      ctx.fillStyle = c.muted;
      ctx.fill();
    } else if (n.kind === 'repo') {
      ctx.rect(x - r * 0.85, y - r * 0.85, r * 1.7, r * 1.7);
      ctx.fillStyle = c.muted;
      ctx.fill();
    } else {
      ctx.arc(x, y, r, 0, 2 * Math.PI);
      ctx.fillStyle = c.ground;
      ctx.fill();
      ctx.lineWidth = 1.3 / scale;
      ctx.strokeStyle = c.muted;
      if (n.kind === 'missing') ctx.setLineDash([2 / scale, 2 / scale]);
      ctx.stroke();
      ctx.setLineDash([]);
    }

    if (n.id === selected) {
      ctx.beginPath();
      ctx.arc(x, y, r + 3.5 / scale, 0, 2 * Math.PI);
      ctx.lineWidth = 2 / scale;
      ctx.strokeStyle = c.accent;
      ctx.stroke();
    }

    // Labels: places (tags, sites, repos) to the right of their marker, notes below.
    // Notes are named once you zoom in, or straight away if well connected.
    // Busy spots keep the label of whichever marker is better connected (drawn first).
    const force = n.id === selected || (hovered !== null && lit.has(n.id));
    const named =
      force || (!hovered && (n.kind === 'note' ? scale > 1.3 || (scale > 0.6 && n.degree >= 3) : scale > 0.55));
    if (!named) return (ctx.globalAlpha = 1), undefined;
    const note = n.kind === 'note';
    const px = (note ? 12 : 11) / scale;
    ctx.font = `${note ? 650 : 500} ${px}px ${c.font}`;
    ctx.lineJoin = 'round';
    ctx.lineWidth = 3.5 / scale;
    ctx.strokeStyle = c.ground;
    ctx.fillStyle = note ? c.ink : c.muted;
    const text = n.label.length > 34 ? n.label.slice(0, 33) + '…' : n.label;
    const w = ctx.measureText(text).width;
    const gap = 3 / scale;
    const fits = note
      ? room(x - w / 2 - gap, y + r, x + w / 2 + gap, y + r + px * 1.3, force)
      : room(x + r, y - px * 0.65, x + r + gap * 2 + w, y + px * 0.65, force);
    if (!fits) return (ctx.globalAlpha = 1), undefined;
    if (note) {
      ctx.textAlign = 'center';
      ctx.textBaseline = 'top';
      ctx.strokeText(text, x, y + r + 3 / scale);
      ctx.fillText(text, x, y + r + 3 / scale);
    } else {
      ctx.textAlign = 'left';
      ctx.textBaseline = 'middle';
      ctx.strokeText(text, x + r + 4 / scale, y);
      ctx.fillText(text, x + r + 4 / scale, y);
    }
    ctx.globalAlpha = 1;
  }

  function drawLink(l: L, ctx: CanvasRenderingContext2D, scale: number) {
    const s = l.source as N;
    const t = l.target as N;
    if (s.x === undefined || t.x === undefined) return;
    const touches = hovered && (s.id === hovered.id || t.id === hovered.id);
    const written = l.kind === 'link';
    ctx.globalAlpha = touches ? 1 : (written ? 0.5 : 0.9) * (hovered ? 1 - 0.85 * fade : 1);
    if (!touches && !written) ctx.globalAlpha *= 0.4;
    ctx.strokeStyle = touches ? c.accent : written ? c.ink : c.muted;
    ctx.lineWidth = (touches ? 1.6 : written ? 1.1 : 0.8) / scale;
    ctx.beginPath();
    ctx.moveTo(s.x, s.y ?? 0);
    ctx.lineTo(t.x, t.y ?? 0);
    ctx.stroke();
    ctx.globalAlpha = 1;
  }

  // ------------------------------------------------------------------ the map

  $effect(() => {
    const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches;
    let fitted = false;
    const g = new ForceGraph<N, L>(host)
      .width(host.clientWidth)
      .height(host.clientHeight)
      .backgroundColor('rgba(0,0,0,0)')
      .autoPauseRedraw(false)
      .nodeLabel(() => '')
      .nodeCanvasObject(drawNode)
      .nodePointerAreaPaint((n, color, ctx) => {
        ctx.fillStyle = color;
        ctx.beginPath();
        ctx.arc(n.x ?? 0, n.y ?? 0, size(n) + 3, 0, 2 * Math.PI);
        ctx.fill();
      })
      .linkCanvasObjectMode(() => 'replace')
      .linkCanvasObject(drawLink)
      .d3VelocityDecay(0.32)
      .warmupTicks(reduced ? 300 : 60)
      .cooldownTicks(reduced ? 0 : 180)
      .onRenderFramePre(() => {
        placed = [];
        fade += ((hovered ? 1 : 0) - fade) * (reduced ? 1 : 0.22);
      })
      .onEngineStop(() => {
        if (!fitted) g.zoomToFit(reduced ? 0 : 500, 72);
        fitted = true;
      })
      .onNodeHover((n) => {
        hovered = n;
        lit = new Set(n ? [n.id, ...(neighbours.get(n.id) ?? [])] : []);
        host.style.cursor = n ? 'pointer' : '';
      })
      .onNodeClick((n) => {
        const name = n.id.slice(n.id.indexOf(':') + 1);
        if (n.kind === 'note') peek(n.id);
        else if (n.kind === 'tag') go(`#/search?q=${encodeURIComponent('#' + name)}`);
        else if (n.kind === 'site') go(`#/search?q=${encodeURIComponent('from:' + name)}`);
        else if (n.kind === 'repo') go(`#/search?q=${encodeURIComponent('repo:' + name)}`);
        else go(`#/new?title=${encodeURIComponent(n.label)}`);
      })
      .onBackgroundClick(() => selected && peek(null));

    // Spread clusters apart, keep loose notes from drifting off, and stop markers overlapping.
    (g.d3Force('charge') as unknown as { strength(f: (n: N) => number): void }).strength((n) =>
      n.kind === 'note' ? -70 - n.degree * 6 : -45,
    );
    (g.d3Force('link') as unknown as { distance(f: (l: L) => number): { strength(f: (l: L) => number): void } })
      .distance((l) => (l.kind === 'link' ? 34 : 52))
      .strength((l) => (l.kind === 'link' ? 0.6 : 0.22));
    g.d3Force('collide', forceCollide<N>((n) => size(n) + 5) as never);
    g.d3Force('x', forceX<N>(0).strength(0.045) as never);
    g.d3Force('y', forceY<N>(0).strength(0.045) as never);
    graph = g;

    // Resizing (e.g. the side panel opening): refit, unless you've zoomed in yourself.
    let refit: ReturnType<typeof setTimeout> | undefined;
    const resize = new ResizeObserver(() => {
      g.width(host.clientWidth).height(host.clientHeight);
      clearTimeout(refit);
      if (fitted && autoFit) refit = setTimeout(() => g.zoomToFit(reduced ? 0 : 300, 72), 120);
    });
    const manual = () => (autoFit = false);
    host.addEventListener('wheel', manual, { passive: true });
    resize.observe(host);

    // Follow light/dark switches.
    const recolor = () => (c = palette());
    const scheme = matchMedia('(prefers-color-scheme: dark)');
    scheme.addEventListener('change', recolor);
    const themed = new MutationObserver(recolor);
    themed.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });

    return () => {
      clearTimeout(refit);
      host.removeEventListener('wheel', manual);
      resize.disconnect();
      scheme.removeEventListener('change', recolor);
      themed.disconnect();
      g._destructor();
      graph = undefined;
    };
  });

  // New data or filters: same map, same positions for what stays.
  $effect(() => {
    if (!data) return;
    const visible = (n: GraphNode) => n.kind === 'note' || show[n.kind as Hub];
    const nodes = data.nodes.filter(visible).map((n) => {
      const kept = known.get(n.id);
      if (kept) return Object.assign(kept, n, { x: kept.x, y: kept.y });
      const fresh: N = { ...n };
      known.set(n.id, fresh);
      return fresh;
    });
    // Better-connected markers first, so they win the room for labels.
    nodes.sort((a, b) => b.degree - a.degree);
    const ids = new Set(nodes.map((n) => n.id));
    const links: L[] = data.edges.filter((e) => ids.has(e.source) && ids.has(e.target)).map((e) => ({ ...e }));
    neighbours.clear();
    for (const l of links) {
      const a = endId(l.source);
      const b = endId(l.target);
      if (!neighbours.has(a)) neighbours.set(a, new Set());
      if (!neighbours.has(b)) neighbours.set(b, new Set());
      neighbours.get(a)!.add(b);
      neighbours.get(b)!.add(a);
    }
    untrack(() => graph?.graphData({ nodes, links }));
  });

  function zoomBy(f: number) {
    autoFit = false;
    graph?.zoom(graph.zoom() * f, 250);
  }
  function fit() {
    autoFit = true;
    graph?.zoomToFit(400, 72);
  }
</script>

<section class="map">
  <header class="head">
    <h1>Graph</h1>
    {#if data}<span class="muted">{noteCount} notes, {linkCount} links</span>{/if}
  </header>

  <div class="layers" role="group" aria-label="Show on the map">
    {#each Object.keys(hubLabels) as Hub[] as h (h)}
      <button class="layer" aria-pressed={show[h]} onclick={() => (show[h] = !show[h])}>
        <svg viewBox="0 0 12 12" aria-hidden="true">
          {#if h === 'tag'}<path d="M6 1.5 10.5 6 6 10.5 1.5 6z" class="fill" />
          {:else if h === 'repo'}<rect x="2.5" y="2.5" width="7" height="7" class="fill" />
          {:else}<circle cx="6" cy="6" r="4" class="ring" class:dashed={h === 'missing'} />{/if}
        </svg>
        {hubLabels[h]}
      </button>
    {/each}
  </div>

  <div class="canvas" bind:this={host}></div>

  {#if !data}
    <div class="loading"><CairnLoader label="Drawing the map" /></div>
  {:else if data.nodes.length === 0}
    <p class="empty">Nothing to map yet. Notes join up through [[links]], #tags, and the sites and repos they came from.</p>
  {/if}

  <ul class="legend" aria-label="Note types">
    {#each Object.entries(kindLabels) as [k, label] (k)}
      <li><span class="dot {k}"></span>{label}</li>
    {/each}
  </ul>

  <div class="zoom">
    <button class="icon-btn" use:tip={{ label: 'Zoom in' }} onclick={() => zoomBy(1.4)}><Icon name="plus" /></button>
    <button class="icon-btn" use:tip={{ label: 'Zoom out' }} onclick={() => zoomBy(1 / 1.4)}><Icon name="minus" /></button>
    <button class="icon-btn" use:tip={{ label: 'Fit everything' }} onclick={fit}><Icon name="fit" /></button>
  </div>
</section>

<style>
  .loading {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    pointer-events: none;
  }
  .map {
    position: relative;
    height: calc(100dvh - 3.6rem);
    background: var(--surface);
    border-left: 1px solid var(--rule);
    overflow: hidden;
  }
  .canvas {
    position: absolute;
    inset: 0;
  }
  /* Everything else floats over the map, out of the way of the markers. */
  .head,
  .layers,
  .legend,
  .zoom,
  .empty {
    position: absolute;
    z-index: 1;
  }
  .head {
    top: 1rem;
    left: 1.5rem;
    display: flex;
    align-items: baseline;
    gap: 0.6rem;
    pointer-events: none;
  }
  .layers {
    top: 1rem;
    right: 1rem;
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0.25rem;
    max-width: calc(100% - 14rem);
  }
  .layer {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    padding: 0.3rem 0.6rem 0.2rem;
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    background: var(--page);
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
    cursor: pointer;
  }
  .layer:hover {
    border-color: var(--muted);
  }
  .layer[aria-pressed='true'] {
    color: var(--ink);
    border-color: var(--ink);
  }
  .layer svg {
    width: 0.75rem;
    height: 0.75rem;
  }
  .layer .fill {
    fill: currentColor;
  }
  .layer .ring {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
  }
  .layer .dashed {
    stroke-dasharray: 2 1.6;
  }
  .layer[aria-pressed='false'] svg {
    opacity: 0.5;
  }
  .legend {
    left: 1.5rem;
    bottom: 1rem;
    display: flex;
    flex-wrap: wrap;
    gap: 0.2rem 0.9rem;
    margin: 0;
    padding: 0;
    list-style: none;
    font-size: 0.8125rem;
    color: var(--muted);
    pointer-events: none;
  }
  .legend li {
    display: flex;
    align-items: center;
    gap: 0.35rem;
  }
  .dot {
    width: 0.6rem;
    height: 0.6rem;
    border-radius: 50%;
    background: var(--blaze-note);
    box-shadow: inset 0 0 0 1px var(--blaze-edge);
  }
  .dot.snippet {
    background: var(--blaze-snippet);
  }
  .dot.idea {
    background: var(--blaze-idea);
  }
  .dot.fix {
    background: var(--blaze-fix);
  }
  .dot.todo {
    background: var(--blaze-todo);
  }
  .zoom {
    right: 1rem;
    bottom: 1rem;
    display: flex;
    background: var(--page);
    border: 1px solid var(--rule);
    border-radius: var(--radius);
  }
  .empty {
    top: 40%;
    left: 50%;
    transform: translateX(-50%);
    width: min(28rem, calc(100% - 3rem));
    text-align: center;
  }
  @media (max-width: 640px) {
    .map {
      height: calc(100dvh - 3.2rem - 3.25rem - env(safe-area-inset-bottom));
      border-left: 0;
    }
    .head {
      left: 1rem;
    }
    .layers {
      top: 3.25rem;
      left: 1rem;
      right: 1rem;
      max-width: none;
      justify-content: flex-start;
    }
    .legend {
      left: 1rem;
      right: 4rem;
      bottom: 3.5rem;
    }
    .zoom {
      bottom: 0.75rem;
    }
  }
</style>
