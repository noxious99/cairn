<script lang="ts">
  // Every shortcut, opened with `?` or the keyboard button in the top bar.
  import Icon from './Icon.svelte';
  import { SHEET, keyLabel } from './shortcuts';

  let { open = $bindable(false) }: { open?: boolean } = $props();
  let dialog: HTMLDialogElement;

  $effect(() => {
    if (open && !dialog.open) dialog.showModal();
    else if (!open && dialog.open) dialog.close();
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<dialog
  bind:this={dialog}
  aria-labelledby="shortcuts-title"
  onclose={() => (open = false)}
  onkeydown={(e) => e.stopPropagation()}
  onclick={(e) => e.target === dialog && dialog.close()}
>
  <header>
    <h2 id="shortcuts-title">Keyboard shortcuts</h2>
    <button class="icon-btn" aria-label="Close" onclick={() => dialog.close()}><Icon name="close" /></button>
  </header>
  <div class="sections">
    {#each SHEET as section (section.title)}
      <section>
        <h3>{section.title}</h3>
        <dl>
          {#each section.rows as [keys, label] (label)}
            <dt>
              {#each keys as k, i (i)}{#if i > 0}<span class="then">{keys[0] === 'g' ? 'then' : keys[0] === 'Shift' ? '+' : '/'}</span>{/if}<kbd>{k === 'Shift' ? 'Shift' : keyLabel(k)}</kbd>{/each}
            </dt>
            <dd>{label}</dd>
          {/each}
        </dl>
      </section>
    {/each}
  </div>
</dialog>

<style>
  dialog {
    width: min(46rem, calc(100vw - 2rem));
    max-height: calc(100dvh - 4rem);
    padding: 0;
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--ink);
    box-shadow: 0 20px 60px rgb(0 0 0 / 0.25);
  }
  dialog::backdrop {
    background: rgb(10 16 18 / 0.45);
  }
  header {
    position: sticky;
    top: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0.75rem 0.75rem 0.5rem 1.25rem;
    background: var(--surface);
    border-bottom: 1px solid var(--rule);
  }
  .sections {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(19rem, 1fr));
    gap: 1.25rem 2rem;
    padding: 1rem 1.25rem 1.5rem;
  }
  h3 {
    font-size: 0.8125rem;
    color: var(--muted);
    margin-bottom: 0.5rem;
  }
  dl {
    display: grid;
    grid-template-columns: 7.5rem 1fr;
    gap: 0.35rem 0.75rem;
    margin: 0;
    font-size: 0.9375rem;
  }
  dt {
    display: flex;
    align-items: center;
    gap: 0.25rem;
  }
  dd {
    margin: 0;
  }
  kbd {
    font-size: 0.75rem;
    min-width: 1.5em;
    text-align: center;
  }
  .then {
    color: var(--muted);
    font-size: 0.75rem;
  }
</style>
