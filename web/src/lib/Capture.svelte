<script lang="ts">
  // The capture box. Ctrl/Cmd+Enter saves. If the server can't be reached the
  // note is kept on this device and sent later.
  import { untrack } from 'svelte';
  import { KINDS, inDesktopApp, type Kind, type NoteDto } from './api';
  import { capture } from './queue';
  import { changed, fail, go, toast } from './state.svelte';

  let {
    text: initialText = '',
    url: initialUrl = '',
    title: initialTitle = '',
    source = undefined,
    sourceTitle = '',
    selectText = false,
    compact = false,
    autofocus = false,
    onsaved,
    oncancel,
  }: {
    text?: string;
    url?: string;
    title?: string;
    source?: 'phone' | 'web' | 'manual';
    /** Page or window the note was captured from. */
    sourceTitle?: string;
    /** Select the pre-filled text, so typing replaces it. */
    selectText?: boolean;
    compact?: boolean;
    autofocus?: boolean;
    onsaved?: (note: NoteDto | 'queued') => void;
    oncancel?: () => void;
  } = $props();

  // Shared links often arrive as "text" only; pull a lone URL out into the link field.
  function splitShared(t: string, u: string): [string, string] {
    if (u || !/^https?:\/\/\S+$/.test(t.trim())) return [t, u];
    return ['', t.trim()];
  }
  // The box starts from these values once; later prop changes don't overwrite typing.
  const [startText, startUrl] = untrack(() => splitShared(initialText, initialUrl));

  let text = $state(startText);
  let url = $state(startUrl);
  let title = $state(untrack(() => initialTitle));
  let kind = $state<Kind>(startUrl ? 'snippet' : 'note');
  let showLink = $state(Boolean(startUrl));
  let saving = $state(false);
  let box: HTMLTextAreaElement;

  const labels: Record<Kind, string> = { note: 'Note', snippet: 'Snippet', idea: 'Idea', fix: 'Fix', todo: 'To do' };
  const empty = $derived(!text.trim() && !title.trim() && !url.trim());

  $effect(() => {
    if (autofocus) box.focus();
    if (selectText) box.select();
  });

  function grow() {
    box.style.height = 'auto';
    box.style.height = Math.min(box.scrollHeight, 480) + 'px';
  }

  async function save() {
    if (empty || saving) return;
    saving = true;
    try {
      const body = text.trim() || url.trim();
      const result = await capture({
        body,
        title: title.trim() || undefined,
        kind,
        url: url.trim() || undefined,
        source: source ?? (inDesktopApp ? 'manual' : /Android|iPhone/.test(navigator.userAgent) ? 'phone' : 'manual'),
        source_title: sourceTitle || initialTitle || undefined,
      });
      if (result === 'queued') {
        toast('Saved on this device. It will be sent when the server answers.');
      } else {
        toast('Saved', { action: { label: 'Open', run: () => go(`#/note/${result.id}`) } });
      }
      text = '';
      url = '';
      title = '';
      kind = 'note';
      showLink = false;
      if (box) box.style.height = 'auto';
      changed();
      onsaved?.(result);
    } catch (e) {
      fail(e);
    } finally {
      saving = false;
    }
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      void save();
    } else if (e.key === 'Escape' && oncancel) {
      oncancel();
    }
  }
</script>

<form
  class="capture"
  class:compact
  onsubmit={(e) => {
    e.preventDefault();
    void save();
  }}
>
  {#if title || initialTitle}
    <input class="title field" bind:value={title} placeholder="Title" onkeydown={keydown} />
  {/if}
  <textarea
    bind:this={box}
    bind:value={text}
    oninput={grow}
    onkeydown={keydown}
    rows={compact ? 3 : 2}
    placeholder="Take a note… use #tags and [[links]]"
    aria-label="Note"
  ></textarea>
  {#if showLink}
    <input class="field url" type="url" bind:value={url} placeholder="https://…" aria-label="Link" onkeydown={keydown} />
  {/if}
  <div class="bar">
    <div class="kinds" role="radiogroup" aria-label="Kind">
      {#each KINDS as k (k)}
        <button
          type="button"
          role="radio"
          aria-checked={kind === k}
          class="kind"
          class:chosen={kind === k}
          onclick={() => (kind = k)}
          title={labels[k]}
        >
          <span class="blaze {k}"></span><span class="label">{labels[k]}</span>
        </button>
      {/each}
    </div>
    <div class="right">
      {#if !showLink}
        <button type="button" class="btn quiet" onclick={() => (showLink = true)}>Add link</button>
      {/if}
      {#if oncancel}
        <button type="button" class="btn quiet" onclick={oncancel}>Cancel</button>
      {/if}
      <button class="btn primary" disabled={empty || saving}>
        {saving ? 'Saving…' : 'Save'}
        {#if !compact}<kbd class="hint">Ctrl ↵</kbd>{/if}
      </button>
    </div>
  </div>
</form>

<style>
  .capture {
    display: grid;
    gap: 0.5rem;
    background: var(--surface);
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    padding: 0.75rem;
  }
  .capture:focus-within {
    border-color: var(--accent);
  }
  textarea {
    width: 100%;
    resize: none;
    border: 0;
    background: transparent;
    font-size: 1.0625rem;
    line-height: 1.5;
    padding: 0.15rem 0.1rem;
    min-height: 3.2em;
  }
  textarea:focus {
    outline: none;
  }
  .compact textarea {
    min-height: 5em;
  }
  .title {
    font-weight: 700;
  }
  .bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    flex-wrap: wrap;
  }
  .kinds {
    display: flex;
    gap: 0.15rem;
    flex-wrap: wrap;
  }
  .kind {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    border: 1px solid transparent;
    background: transparent;
    border-radius: var(--radius);
    padding: 0.25rem 0.45rem 0.15rem;
    cursor: pointer;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }
  .kind .blaze {
    height: 0.9rem;
    width: 0.4rem;
  }
  .kind.chosen {
    border-color: var(--rule);
    background: var(--page);
    color: var(--ink);
  }
  .right {
    display: flex;
    gap: 0.35rem;
    margin-left: auto;
  }
  .hint {
    font-size: 0.6875rem;
    background: transparent;
    border-color: color-mix(in srgb, var(--accent-ink) 40%, transparent);
    color: inherit;
  }
  @media (max-width: 640px) {
    .kind .label {
      display: none;
    }
    .hint {
      display: none;
    }
  }
</style>
