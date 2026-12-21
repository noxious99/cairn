<script lang="ts">
  // The Shelf: put a link or some text here on one device, pick it up on another.
  // Paste anywhere on the page (Ctrl+V) to put it straight on.
  import Icon from '../lib/Icon.svelte';
  import ShelfRow from '../lib/ShelfRow.svelte';
  import { put, shelf, splitLink } from '../lib/shelf.svelte';
  import Skeleton from '../lib/Skeleton.svelte';
  import { typingIn } from '../lib/shortcuts';
  import { fail } from '../lib/state.svelte';

  let draft = $state('');
  let busy = $state(false);
  let box: HTMLTextAreaElement;
  const canPaste = typeof navigator.clipboard?.readText === 'function';

  async function add(text: string) {
    if (!text.trim() || busy) return;
    busy = true;
    if (await put(splitLink(text))) draft = '';
    busy = false;
  }

  async function pasteButton() {
    try {
      const text = await navigator.clipboard.readText();
      if (text.trim()) await add(text);
      else box.focus();
    } catch {
      // Permission refused: let them paste by hand.
      box.focus();
    }
  }

  /** Ctrl+V with nothing focused puts the clipboard straight on the Shelf. */
  function onpaste(e: ClipboardEvent) {
    if (typingIn(e.target)) return;
    const text = e.clipboardData?.getData('text') ?? '';
    if (!text.trim()) return;
    e.preventDefault();
    void add(text).catch(fail);
  }
</script>

<svelte:window {onpaste} />

<section class="view">
  <header class="head">
    <h1>Shelf</h1>
    <p class="muted">Put a link or some text here on one device, pick it up on another. Things leave after 7 days.</p>
  </header>

  <form
    class="add"
    onsubmit={(e) => {
      e.preventDefault();
      void add(draft);
    }}
  >
    <textarea
      bind:this={box}
      bind:value={draft}
      rows="1"
      placeholder="Paste a link or some text"
      aria-label="Link or text to put on the Shelf"
      onkeydown={(e) => {
        if (e.key === 'Enter' && !e.shiftKey) {
          e.preventDefault();
          void add(draft);
        }
      }}
    ></textarea>
    {#if canPaste && !draft}
      <button type="button" class="btn" onclick={pasteButton} disabled={busy}><Icon name="paste" size="1rem" />Paste</button>
    {/if}
    <button class="btn primary" disabled={!draft.trim() || busy}>{busy ? 'Putting…' : 'Put on Shelf'}</button>
  </form>
  <p class="tip small muted desktop-only">Tip: press <kbd>Ctrl</kbd> <kbd>V</kbd> anywhere on this page.</p>

  {#if !shelf.loaded && shelf.error}
    <p class="empty">
      Couldn't load the Shelf: {shelf.error}. If it says "no such endpoint", the server is older than this app; deploy
      the new server and it loads by itself.
    </p>
  {:else if !shelf.loaded}
    <Skeleton rows={3} label="Loading the Shelf" />
  {:else if shelf.items.length === 0}
    <p class="empty">
      The Shelf is empty. On your phone, share a link to Cairn and choose <strong>Put on Shelf</strong>; it shows up
      here, and on your computer as a card in the corner.
    </p>
  {:else}
    <ul class="list">
      {#each shelf.items as item (item.id)}
        <ShelfRow {item} />
      {/each}
    </ul>
  {/if}
  {#if shelf.offline}
    <p class="small muted">Can't reach the server; showing the Shelf as it was. Trying again…</p>
  {/if}
</section>

<style>
  .head {
    margin: 0.5rem 0 1rem;
  }
  .head h1 {
    margin: 0 0 0.25rem;
  }
  .head p {
    margin: 0;
  }
  .add {
    max-width: 52rem;
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    align-items: center;
    background: var(--surface);
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    padding: 0.4rem 0.4rem 0.4rem 0.75rem;
  }
  .add:focus-within {
    border-color: var(--accent);
  }
  textarea {
    flex: 1 1 14rem;
    resize: none;
    border: 0;
    background: transparent;
    font-size: 1rem;
    line-height: 1.5;
    padding: 0.2rem 0;
    field-sizing: content;
    max-height: 8rem;
  }
  textarea:focus {
    outline: none;
  }
  .tip {
    margin: 0.4rem 0 1.25rem;
  }
  .list {
    margin-top: 0.5rem;
  }
  @media (max-width: 640px) {
    .desktop-only {
      display: none;
    }
    .list {
      margin-top: 1rem;
    }
    .add {
      padding: 0.5rem;
    }
    textarea {
      flex-basis: 100%;
      padding: 0.2rem 0.25rem;
    }
    .add .btn {
      flex: 1;
      justify-content: center;
    }
  }
</style>
