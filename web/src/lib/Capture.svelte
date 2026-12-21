<script lang="ts">
  // The capture box. Ctrl/Cmd+Enter saves. If the server can't be reached the
  // note is kept on this device and sent later. With `shelf`, it can also put
  // what's in it on the Shelf instead (Ctrl/Cmd+Shift+Enter).
  import { tick, untrack } from 'svelte';
  import { KINDS, inDesktopApp, type Kind, type NoteDto, type TagCount } from './api';
  import Icon from './Icon.svelte';
  import { capture } from './queue';
  import { put, splitLink } from './shelf.svelte';
  import { changed, fail, go, toast } from './state.svelte';
  import { knownTags, matchTags, tagAtCaret } from './tags';
  import TopicPicker from './TopicPicker.svelte';

  let {
    text: initialText = '',
    url: initialUrl = '',
    title: initialTitle = '',
    source = undefined,
    sourceTitle = '',
    selectText = false,
    compact = false,
    autofocus = false,
    shelf = false,
    onsaved,
    onshelved,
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
    /** Offer "Put on Shelf" next to Save. */
    shelf?: boolean;
    onsaved?: (note: NoteDto | 'queued') => void;
    onshelved?: () => void;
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
  let topics = $state<string[]>([]);
  let saving = $state<false | 'note' | 'shelf'>(false);
  let box: HTMLTextAreaElement;

  // Tag suggestions while typing #…
  type Suggest = { start: number; typed: string; items: TagCount[]; index: number };
  let suggest = $state<Suggest | null>(null);
  let suggestRun = 0;

  async function updateSuggest() {
    const at = box.selectionStart === box.selectionEnd ? tagAtCaret(text, box.selectionStart) : null;
    if (!at) {
      suggest = null;
      return;
    }
    const run = ++suggestRun;
    const items = matchTags(await knownTags(), at.typed);
    if (run !== suggestRun) return; // typed again meanwhile
    // Nothing to offer, or the only match is exactly what's typed.
    const pointless = items.length === 0 || (items.length === 1 && items[0].tag === at.typed.toLowerCase());
    suggest = pointless ? null : { ...at, items, index: 0 };
  }

  async function accept(tag: string) {
    if (!suggest) return;
    const end = suggest.start + 1 + suggest.typed.length;
    const after = text.slice(end);
    const insert = `#${tag}${after.startsWith(' ') ? '' : ' '}`;
    text = text.slice(0, suggest.start) + insert + after;
    const caret = suggest.start + insert.length + (after.startsWith(' ') ? 1 : 0);
    suggest = null;
    await tick();
    box.focus();
    box.setSelectionRange(caret, caret);
    grow();
  }

  const labels: Record<Kind, string> = { note: 'Note', snippet: 'Snippet', idea: 'Idea', fix: 'Fix', todo: 'To do' };
  const empty = $derived(!text.trim() && !title.trim() && !url.trim());
  // Topics show once there's something to file, or one has been added.
  const showTopics = $derived(!empty || topics.length > 0);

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
    saving = 'note';
    try {
      const body = text.trim() || url.trim();
      const result = await capture({
        body,
        title: title.trim() || undefined,
        kind,
        tags: topics,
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
      topics = [];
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

  /** Put what's in the box on the Shelf instead of saving a note. */
  async function shelveIt() {
    if (empty || saving) return;
    saving = 'shelf';
    const link = url.trim();
    const words = text.trim();
    const item = link ? { url: link, title: title.trim() || undefined, text: words || undefined } : splitLink(words);
    if (!link && title.trim()) item.title = title.trim();
    if (await put(item)) {
      text = url = title = '';
      topics = [];
      showLink = false;
      onshelved?.();
    }
    saving = false;
  }

  function keydown(e: KeyboardEvent) {
    if (suggest && !e.ctrlKey && !e.metaKey && !e.altKey) {
      const n = suggest.items.length;
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        suggest.index = (suggest.index + (e.key === 'ArrowDown' ? 1 : n - 1)) % n;
        return;
      }
      if (e.key === 'Enter' || e.key === 'Tab') {
        e.preventDefault();
        void accept(suggest.items[suggest.index].tag);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        suggest = null;
        return;
      }
    }
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      if (e.shiftKey && shelf) void shelveIt();
      else void save();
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
    oninput={() => {
      grow();
      void updateSuggest();
    }}
    onkeydown={keydown}
    onkeyup={(e) => ['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key) && updateSuggest()}
    onclick={updateSuggest}
    onblur={() => (suggest = null)}
    rows={compact ? 3 : 2}
    placeholder="Take a note… use #tags and [[links]]"
    aria-label="Note"
    aria-autocomplete="list"
    aria-controls="tag-suggestions"
    aria-activedescendant={suggest ? `tag-option-${suggest.index}` : undefined}
  ></textarea>
  {#if suggest}
    <ul class="suggest" id="tag-suggestions" role="listbox" aria-label="Tags">
      {#each suggest.items as t, i (t.tag)}
        <li
          id="tag-option-{i}"
          role="option"
          aria-selected={i === suggest.index}
          onmousedown={(e) => {
            e.preventDefault();
            void accept(t.tag);
          }}
        >
          #{t.tag}<span class="count">{t.count}</span>
        </li>
      {/each}
      <li class="hint" aria-hidden="true">↑↓ choose, Enter add, Esc hide</li>
    </ul>
  {/if}
  {#if showTopics}
    <TopicPicker bind:tags={topics} {text} />
  {/if}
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
      {#if shelf}
        <button
          type="button"
          class="btn"
          disabled={empty || saving !== false}
          onclick={shelveIt}
          title="Put it on the Shelf to pick up on another device (Ctrl+Shift+Enter)"
        >
          {#if saving === 'shelf'}<span class="spinner" aria-hidden="true"></span>{:else}<Icon name="shelf" size="1rem" />{/if}Put on Shelf
        </button>
      {/if}
      <button class="btn primary" disabled={empty || saving !== false}>
        {#if saving === 'note'}<span class="spinner" aria-hidden="true"></span>Saving{:else}Save{/if}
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
  .suggest {
    list-style: none;
    margin: -0.25rem 0 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem;
  }
  .suggest li {
    display: inline-flex;
    align-items: baseline;
    gap: 0.35rem;
    padding: 0.2rem 0.5rem 0.1rem;
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    background: var(--page);
    font-size: 0.875rem;
    font-weight: 600;
    cursor: pointer;
  }
  .suggest li[aria-selected='true'] {
    background: var(--ink);
    border-color: var(--ink);
    color: var(--page);
  }
  .suggest .count {
    font-weight: 400;
    font-size: 0.75rem;
    opacity: 0.7;
  }
  .suggest .hint {
    border: 0;
    background: none;
    color: var(--muted);
    font-weight: 400;
    font-size: 0.75rem;
    cursor: default;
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
    .suggest .hint {
      display: none;
    }
    .kind .label {
      display: none;
    }
    .hint {
      display: none;
    }
  }
</style>
