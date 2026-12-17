<script lang="ts">
  // Pick a note's kind: click, ↑/↓ and Enter, or 1–5.
  import { KINDS, type Kind } from './api';

  let { current, onpick, onclose }: { current: Kind; onpick: (k: Kind) => void; onclose: () => void } = $props();

  const labels: Record<Kind, string> = { note: 'Note', snippet: 'Snippet', idea: 'Idea', fix: 'Fix', todo: 'To do' };
  let menu: HTMLDivElement;

  $effect(() => {
    menu.querySelector<HTMLButtonElement>('[aria-checked="true"]')?.focus();
    const outside = (e: PointerEvent) => !menu.contains(e.target as Node) && onclose();
    // Next tick, so the click that opened the menu doesn't close it.
    const t = setTimeout(() => addEventListener('pointerdown', outside));
    return () => {
      clearTimeout(t);
      removeEventListener('pointerdown', outside);
    };
  });

  function keydown(e: KeyboardEvent) {
    const items = [...menu.querySelectorAll<HTMLButtonElement>('button')];
    const at = items.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key >= '1' && e.key <= String(KINDS.length)) onpick(KINDS[Number(e.key) - 1]);
    else if (e.key === 'ArrowDown') items[(at + 1) % items.length].focus();
    else if (e.key === 'ArrowUp') items[(at - 1 + items.length) % items.length].focus();
    else if (e.key === 'Escape' || e.key === 'Tab') onclose();
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<!-- svelte-ignore a11y_interactive_supports_focus -->
<div class="kind-menu" role="menu" aria-label="Type" tabindex="-1" bind:this={menu} onkeydown={keydown}>
  {#each KINDS as k, i (k)}
    <button role="menuitemradio" aria-checked={k === current} onclick={() => onpick(k)}>
      <span class="blaze {k}"></span>
      <span class="label">{labels[k]}</span>
      <kbd>{i + 1}</kbd>
    </button>
  {/each}
</div>

<style>
  .kind-menu {
    position: absolute;
    z-index: 15;
    top: 2.4rem;
    left: 0;
    display: grid;
    min-width: 10rem;
    padding: 0.25rem;
    background: var(--surface);
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    box-shadow: 0 6px 20px rgb(0 0 0 / 0.14);
  }
  button {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    padding: 0.35rem 0.5rem 0.25rem;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    font-size: 0.875rem;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
  }
  button:hover,
  button:focus-visible {
    background: var(--sunk);
    outline: none;
  }
  button[aria-checked='true'] .label {
    text-decoration: underline;
    text-decoration-thickness: 2px;
    text-underline-offset: 0.2em;
  }
  .blaze {
    width: 0.4rem;
    height: 0.95rem;
  }
  .label {
    flex: 1;
  }
  kbd {
    font-size: 0.6875rem;
    color: var(--muted);
    background: transparent;
  }
</style>
