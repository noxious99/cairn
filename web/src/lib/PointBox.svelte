<script lang="ts">
  // One line to save a study point: Enter saves it, the subject is guessed from
  // where you are and shown at the end of the line. `#` picks another one.
  import { tick, untrack } from 'svelte';
  import Icon from './Icon.svelte';
  import { fail } from './state.svelte';
  import { store } from './store';
  import { knownTags, matchTags, tagAtCaret } from './tags';

  let {
    source,
    url,
    quote = $bindable(),
    subject: fixed,
    text = $bindable(''),
    autofocus = false,
    framed = false,
    placeholder = 'What do you want to look at again?',
    onsaved,
    oncancel,
    onexpand,
  }: {
    /** The page, document or window it's about. */
    source?: string;
    url?: string;
    /** What was highlighted. */
    quote?: string;
    /** Start from this subject instead of guessing. */
    subject?: string | null;
    text?: string;
    autofocus?: boolean;
    framed?: boolean;
    placeholder?: string;
    onsaved?: (subject: string | null) => void;
    oncancel?: () => void;
    /** Tab: carry on in the full capture box. */
    onexpand?: (draft: { text: string; quote?: string; subject: string | null }) => void;
  } = $props();

  let box: HTMLTextAreaElement;
  let guessed = $state<string | null>(null);
  /** Chosen by hand: `null` for no subject, `undefined` when not chosen. */
  let chosen = $state<string | null | undefined>(undefined);
  let saving = $state(false);
  const subject = $derived(chosen !== undefined ? chosen : fixed !== undefined ? fixed : guessed);
  const empty = $derived(!text.trim() && !quote?.trim());

  $effect(() => {
    if (fixed !== undefined) return;
    store.guessSubject(source, url).then((s) => (guessed = s), () => {});
  });
  $effect(() => {
    void source;
    void url;
    untrack(() => (chosen = undefined));
  });
  $effect(() => {
    if (autofocus) box.focus();
  });
  $effect(() => {
    void text;
    box.style.height = 'auto';
    box.style.height = Math.min(box.scrollHeight, 200) + 'px';
  });

  export function focus() {
    box.focus();
    box.setSelectionRange(text.length, text.length);
  }

  // ------------------------------------------------------- picking a subject

  type Choice = { value: string | null; label: string };
  type Suggest = { start: number; typed: string; choices: Choice[]; index: number };
  let suggest = $state<Suggest | null>(null);
  let run = 0;

  async function look() {
    const mine = ++run;
    const at = box.selectionStart === box.selectionEnd ? tagAtCaret(text, box.selectionStart) : null;
    if (!at) return void (suggest = null);
    const typed = at.typed.toLowerCase();
    const known = matchTags(await knownTags(), typed, 6);
    if (mine !== run) return;
    const choices: Choice[] = known.map((t) => ({ value: t.tag, label: `#${t.tag}` }));
    if (typed && !known.some((t) => t.tag === typed)) choices.push({ value: typed, label: `New: #${typed}` });
    if (subject) choices.push({ value: null, label: 'No subject' });
    // The one that starts with what's typed, else what's typed.
    const index = known[0]?.tag.startsWith(typed) ? 0 : choices.findIndex((c) => c.value === typed);
    suggest = choices.length ? { ...at, choices, index: Math.max(0, index) } : null;
  }

  /** Take the `#…` out of the line and make it the subject. */
  async function choose(tag: string | null) {
    if (!suggest) return;
    const end = suggest.start + 1 + suggest.typed.length;
    const before = text.slice(0, suggest.start);
    const after = text.slice(end);
    text = before.trimEnd() && after.trim() ? `${before.trimEnd()} ${after.trimStart()}` : before + after.trimStart();
    chosen = tag;
    suggest = null;
    await tick();
    box.focus();
    box.setSelectionRange(before.length, before.length);
  }

  /** The chip was clicked: start typing a subject. */
  async function pick() {
    text = text.trimEnd() ? `${text.trimEnd()} #` : '#';
    await tick();
    focus();
    await look();
  }

  // ------------------------------------------------------------------ saving

  async function save() {
    if (empty || saving) return;
    saving = true;
    try {
      const w = await store.addPoint({ text, quote, subject: subject ?? undefined, source, url });
      const saved = (w.changes?.[0]?.point as { subject?: string } | undefined)?.subject ?? null;
      text = '';
      quote = undefined;
      chosen = undefined;
      if (fixed === undefined) guessed = saved;
      onsaved?.(saved);
    } catch (e) {
      fail(e);
    } finally {
      saving = false;
    }
  }

  function keydown(e: KeyboardEvent) {
    if (e.isComposing) return; // an input method (Bangla, say) is using the key
    const plain = !e.ctrlKey && !e.metaKey && !e.altKey;
    if (suggest && plain) {
      const n = suggest.choices.length;
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        suggest.index = (suggest.index + (e.key === 'ArrowDown' ? 1 : n - 1)) % n;
        return;
      }
      // Both take the marked subject; Enter saves the point with it too.
      if (e.key === 'Tab' || e.key === 'Enter') {
        e.preventDefault();
        void choose(suggest.choices[suggest.index].value).then(() => (e.key === 'Enter' && !e.shiftKey ? save() : undefined));
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        suggest = null;
        return;
      }
    }
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      void save();
    } else if (e.key === 'Tab' && !e.shiftKey && plain && onexpand) {
      e.preventDefault();
      onexpand({ text, quote, subject });
    } else if (e.key === 'Escape' && oncancel) {
      e.preventDefault();
      e.stopPropagation();
      oncancel();
    }
  }

  /** A passage pasted into an empty line is what the point is about, not its words. */
  function paste(e: ClipboardEvent) {
    const pasted = e.clipboardData?.getData('text').trim() ?? '';
    if (quote || text.trim() || !(pasted.includes('\n') || pasted.length > 160)) return;
    e.preventDefault();
    quote = pasted;
  }
</script>

<div class="point" class:framed>
  <div class="line">
    <textarea
      bind:this={box}
      bind:value={text}
      rows="1"
      placeholder={quote ? 'Add a word about it, or press Enter' : placeholder}
      aria-label="Study point"
      aria-autocomplete="list"
      oninput={look}
      onkeydown={keydown}
      onpaste={paste}
      onblur={() => (suggest = null)}
    ></textarea>
    <button type="button" class="chip" class:none={!subject} title="Change the subject (type #)" onmousedown={(e) => e.preventDefault()} onclick={pick}>
      {subject ? `#${subject}` : 'No subject'}
    </button>
    {#if framed}
      <button type="button" class="btn primary" disabled={empty || saving} onclick={save}>Save</button>
    {/if}
  </div>
  {#if suggest}
    <ul class="suggest" role="listbox" aria-label="Subjects">
      {#each suggest.choices as c, i (c.label)}
        <li
          class:off={c.value === null}
          role="option"
          aria-selected={i === suggest.index}
          onmousedown={(e) => {
            e.preventDefault();
            void choose(c.value);
          }}>{c.label}</li>
      {/each}
    </ul>
  {/if}
  {#if quote}
    <p class="quote small">
      <span>{quote}</span>
      <button type="button" class="icon-btn" aria-label="Leave out the highlighted text" onmousedown={(e) => e.preventDefault()} onclick={() => (quote = undefined)}>
        <Icon name="close" size="0.85rem" />
      </button>
    </p>
  {/if}
</div>

<style>
  .point {
    display: grid;
    gap: 0.45rem;
  }
  .framed {
    background: var(--surface);
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    padding: 0.6rem 0.7rem;
  }
  .framed:focus-within {
    border-color: var(--accent);
  }
  .line {
    display: flex;
    align-items: center;
    gap: 0.6rem;
  }
  textarea {
    flex: 1;
    min-width: 0;
    resize: none;
    border: 0;
    background: transparent;
    font-size: 1.0625rem;
    line-height: 1.5;
    padding: 0.15rem 0.1rem 0;
    overflow: hidden;
  }
  textarea:focus {
    outline: none;
  }
  .chip {
    flex: none;
    max-width: 12rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    border: 0;
    border-radius: 999px;
    padding: 0.15rem 0.7rem 0.1rem;
    background: color-mix(in srgb, var(--accent) 22%, var(--surface));
    font-size: 0.8125rem;
    font-weight: 600;
    cursor: pointer;
  }
  .chip.none {
    background: transparent;
    box-shadow: inset 0 0 0 1px var(--rule);
    color: var(--muted);
  }
  .suggest {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
  }
  .suggest li {
    padding: 0.2rem 0.55rem 0.1rem;
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    background: var(--page);
    font-size: 0.875rem;
    font-weight: 600;
    cursor: pointer;
  }
  .suggest .off {
    color: var(--muted);
    font-weight: 400;
  }
  .suggest li[aria-selected='true'] {
    background: var(--ink);
    border-color: var(--ink);
    color: var(--page);
  }
  .quote {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    margin: 0;
    padding-left: 0.6rem;
    border-left: 3px solid var(--rule);
    color: var(--muted);
  }
  .quote span {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .quote .icon-btn {
    width: 1.4rem;
    height: 1.4rem;
  }
  @media (max-width: 640px) {
    .framed .line {
      flex-wrap: wrap;
    }
    .framed textarea {
      flex-basis: 100%;
    }
    .framed .btn {
      margin-left: auto;
    }
  }
</style>
