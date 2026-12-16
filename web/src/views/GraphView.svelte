<script lang="ts">
  // The note graph: notes coloured by kind, joined by [[links]] and by the tags,
  // sites and repos they share. Click a note to open it.
  import ForceGraph from 'force-graph';
  import { api, type Graph, type GraphNode } from '../lib/api';
  import { fail, go } from '../lib/state.svelte';

  let host: HTMLDivElement;
  let data = $state<Graph | null>(null);
  let show = $state({ tag: true, site: true, repo: false, missing: true });

  $effect(() => {
    api.graph().then((g) => (data = g), fail);
  });

  function colors() {
    const s = getComputedStyle(document.documentElement);
    const v = (name: string) => s.getPropertyValue(name).trim();
    return {
      note: v('--blaze-note'),
      snippet: v('--blaze-snippet'),
      idea: v('--blaze-idea'),
      fix: v('--blaze-fix'),
      todo: v('--blaze-todo'),
      hub: v('--muted'),
      edge: v('--rule'),
      ink: v('--ink'),
      page: v('--page'),
      font: v('--font'),
    };
  }

  type N = GraphNode & { x?: number; y?: number };

  $effect(() => {
    if (!data) return;
    const c = colors();
    const keep = (n: GraphNode) => n.kind === 'note' || show[n.kind as keyof typeof show];
    const nodes: N[] = data.nodes.filter(keep).map((n) => ({ ...n }));
    const ids = new Set(nodes.map((n) => n.id));
    const links = data.edges
      .filter((e) => ids.has(e.source) && ids.has(e.target))
      .map((e) => ({ ...e }));

    let fitted = false;
    const size = (n: N) => (n.kind === 'note' ? 3 + Math.sqrt(n.degree) * 1.6 + n.priority : 2.5 + Math.sqrt(n.degree));

    const graph = new ForceGraph<N>(host)
      .width(host.clientWidth)
      .height(host.clientHeight)
      .backgroundColor('rgba(0,0,0,0)')
      .graphData({ nodes, links })
      .nodeLabel((n) => n.label)
      .linkColor((l) => ((l as { kind: string }).kind === 'link' ? c.ink : c.edge))
      .linkWidth((l) => ((l as { kind: string }).kind === 'link' ? 1.2 : 0.6))
      .cooldownTicks(120)
      .onEngineStop(() => {
        if (!fitted) graph.zoomToFit(400, 48);
        fitted = true;
      })
      .nodeCanvasObject((n, ctx, scale) => {
        const r = size(n);
        const x = n.x ?? 0;
        const y = n.y ?? 0;
        ctx.beginPath();
        if (n.kind === 'note') {
          // A small upright blaze for notes.
          ctx.rect(x - r * 0.45, y - r, r * 0.9, r * 2);
          ctx.fillStyle = c[n.note_kind ?? 'note'];
          ctx.fill();
          ctx.lineWidth = 0.6;
          ctx.strokeStyle = c.ink;
          ctx.stroke();
        } else {
          ctx.arc(x, y, r, 0, 2 * Math.PI);
          if (n.kind === 'missing') {
            ctx.lineWidth = 1;
            ctx.strokeStyle = c.hub;
            ctx.stroke();
          } else {
            ctx.fillStyle = c.hub;
            ctx.fill();
          }
        }
        if (scale > 1.6 || (scale > 0.9 && (n.kind !== 'note' || nodes.length < 40))) {
          const fontSize = 11 / scale;
          ctx.font = `${n.kind === 'note' ? 600 : 400} ${fontSize}px ${c.font}`;
          ctx.fillStyle = n.kind === 'note' ? c.ink : c.hub;
          ctx.textAlign = 'center';
          ctx.textBaseline = 'top';
          const label = n.label.length > 32 ? n.label.slice(0, 31) + '…' : n.label;
          ctx.fillText(label, x, y + r + 2 / scale);
        }
      })
      .nodePointerAreaPaint((n, color, ctx) => {
        ctx.fillStyle = color;
        ctx.beginPath();
        ctx.arc(n.x ?? 0, n.y ?? 0, size(n) + 2, 0, 2 * Math.PI);
        ctx.fill();
      })
      .onNodeClick((n) => {
        const name = n.id.slice(n.id.indexOf(':') + 1);
        if (n.kind === 'note') go(`#/note/${n.id}`);
        else if (n.kind === 'tag') go(`#/search?q=${encodeURIComponent('#' + name)}`);
        else if (n.kind === 'site') go(`#/search?q=${encodeURIComponent('from:' + name)}`);
        else if (n.kind === 'repo') go(`#/search?q=${encodeURIComponent('repo:' + name)}`);
        else go(`#/new?title=${encodeURIComponent(n.label)}`);
      });

    const resize = new ResizeObserver(() => graph.width(host.clientWidth).height(host.clientHeight));
    resize.observe(host);
    return () => {
      resize.disconnect();
      graph._destructor();
    };
  });
</script>

<section class="graph-view">
  <header class="head">
    <h1>Graph</h1>
    <div class="toggles" role="group" aria-label="Show">
      <label><input type="checkbox" bind:checked={show.tag} /> Tags</label>
      <label><input type="checkbox" bind:checked={show.site} /> Sites</label>
      <label><input type="checkbox" bind:checked={show.repo} /> Repos</label>
      <label><input type="checkbox" bind:checked={show.missing} /> Unwritten links</label>
    </div>
  </header>
  {#if data && data.nodes.length === 0}
    <p class="empty">Nothing to draw yet. Notes connect through [[links]], #tags, and the sites and repos they came from.</p>
  {/if}
  <div class="canvas" bind:this={host}></div>
</section>

<style>
  .graph-view {
    display: flex;
    flex-direction: column;
    height: calc(100dvh - 6.25rem);
    padding: 0.5rem 0 0;
  }
  .head {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 0.5rem 1.5rem;
    margin-bottom: 0.5rem;
  }
  .toggles {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 1rem;
    font-size: 0.875rem;
    color: var(--muted);
  }
  .canvas {
    flex: 1;
    min-height: 20rem;
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    background: var(--surface);
    overflow: hidden;
  }
  @media (max-width: 640px) {
    .graph-view {
      height: calc(100dvh - 10rem);
    }
  }
</style>
