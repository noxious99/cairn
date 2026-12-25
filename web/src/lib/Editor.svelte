<script lang="ts">
  // Markdown editor (CodeMirror 6), styled from the app's colour tokens.
  import {
    autocompletion,
    closeCompletion,
    completionKeymap,
    completionStatus,
    type CompletionContext,
    type CompletionResult,
  } from '@codemirror/autocomplete';
  import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
  import { markdown, markdownLanguage } from '@codemirror/lang-markdown';
  import { HighlightStyle, syntaxHighlighting } from '@codemirror/language';
  import { languages } from '@codemirror/language-data';
  import { EditorState, Prec } from '@codemirror/state';
  import { EditorView, keymap, placeholder as placeholderExt } from '@codemirror/view';
  import { tags } from '@lezer/highlight';
  import { untrack } from 'svelte';
  import { TAG_CHARS, knownTags, tagAtCaret } from './tags';

  let {
    value = $bindable(''),
    placeholder = '',
    onchange,
    autofocus = false,
  }: { value?: string; placeholder?: string; onchange?: (v: string) => void; autofocus?: boolean } = $props();

  let host: HTMLDivElement;

  const style = HighlightStyle.define([
    { tag: tags.heading1, fontWeight: '800', fontSize: '1.3em' },
    { tag: tags.heading2, fontWeight: '750', fontSize: '1.15em' },
    { tag: [tags.heading3, tags.heading4], fontWeight: '700' },
    { tag: tags.strong, fontWeight: '700' },
    { tag: tags.emphasis, fontStyle: 'italic' },
    { tag: tags.link, color: 'var(--accent)' },
    { tag: tags.url, color: 'var(--accent)' },
    { tag: tags.monospace, fontFamily: 'var(--mono)' },
    { tag: tags.quote, color: 'var(--muted)' },
    { tag: [tags.processingInstruction, tags.meta, tags.contentSeparator], color: 'var(--muted)' },
    { tag: [tags.keyword, tags.operator], color: 'var(--blaze-todo)' },
    { tag: [tags.string, tags.special(tags.string)], color: 'var(--blaze-fix)' },
    { tag: [tags.number, tags.bool, tags.atom], color: 'var(--blaze-snippet)' },
    { tag: tags.comment, color: 'var(--muted)', fontStyle: 'italic' },
  ]);

  const theme = EditorView.theme({
    '&': { fontSize: '1rem', background: 'transparent', color: 'var(--ink)' },
    '.cm-content': { fontFamily: 'var(--font)', lineHeight: '1.6', padding: '0.5rem 0', caretColor: 'var(--ink)' },
    '.cm-line': { padding: '0 0.25rem' },
    '&.cm-focused': { outline: 'none' },
    '.cm-cursor': { borderLeftColor: 'var(--ink)' },
    '.cm-selectionBackground, &.cm-focused .cm-selectionBackground, ::selection': {
      background: 'color-mix(in srgb, var(--accent) 28%, transparent) !important',
    },
    '.cm-placeholder': { color: 'var(--muted)' },
    '.cm-tooltip': { background: 'var(--surface)', border: '1px solid var(--rule)', borderRadius: 'var(--radius)' },
    '.cm-tooltip.cm-tooltip-autocomplete > ul': { fontFamily: 'var(--font)', fontSize: '0.875rem', maxHeight: '14rem' },
    '.cm-tooltip-autocomplete > ul > li': { padding: '0.2rem 0.6rem' },
    '.cm-tooltip-autocomplete > ul > li[aria-selected]': { background: 'var(--ink)', color: 'var(--page)' },
    '.cm-completionLabel::before': { content: '"#"' },
    '.cm-completionDetail': { marginLeft: '0.75rem', fontStyle: 'normal', opacity: '0.7' },
  });

  /** Suggest existing tags after `#`. */
  async function tagCompletions(ctx: CompletionContext): Promise<CompletionResult | null> {
    const line = ctx.state.doc.lineAt(ctx.pos);
    const at = tagAtCaret(line.text, ctx.pos - line.from);
    if (!at) return null;
    const tags = await knownTags();
    if (!tags.length) return null;
    return {
      from: line.from + at.start + 1,
      options: tags.map((t, i) => ({ label: t.tag, detail: String(t.count), boost: -i / tags.length })),
      validFor: TAG_CHARS,
    };
  }

  let view: EditorView | undefined;

  $effect(() => {
    const doc = untrack(() => value);
    view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc,
        extensions: [
          history(),
          autocompletion({ override: [tagCompletions], icons: false, activateOnTyping: true, defaultKeymap: false }),
          // Esc closes the tag list only when it's showing; otherwise it reaches the page
          // (to stop editing). The stock binding also swallowed it while a lookup was pending.
          Prec.highest(
            keymap.of([
              { key: 'Escape', run: (v) => completionStatus(v.state) === 'active' && closeCompletion(v) },
              ...completionKeymap.filter((b) => b.key !== 'Escape'),
            ]),
          ),
          keymap.of([...defaultKeymap, ...historyKeymap, indentWithTab]),
          markdown({ base: markdownLanguage, codeLanguages: languages }),
          syntaxHighlighting(style),
          EditorView.lineWrapping,
          theme,
          placeholderExt(placeholder),
          EditorView.updateListener.of((u) => {
            if (u.docChanged) {
              value = u.state.doc.toString();
              onchange?.(value);
            }
          }),
        ],
      }),
    });
    if (autofocus) view.focus();
    return () => view?.destroy();
  });

  /**
   * Replace the whole text (e.g. after reloading the note). The only way text
   * gets in from outside: syncing on every `value` change let a slow save reply
   * overwrite what was typed while it was in flight.
   */
  export function reset(text: string) {
    value = text;
    if (!view) return;
    const old = view.state.doc.toString();
    if (old === text) return;
    // Only the part that differs, so the caret stays where it is.
    const most = Math.min(old.length, text.length);
    let from = 0;
    while (from < most && old[from] === text[from]) from++;
    let end = 0;
    while (end < most - from && old[old.length - 1 - end] === text[text.length - 1 - end]) end++;
    view.dispatch({ changes: { from, to: old.length - end, insert: text.slice(from, text.length - end) } });
  }
</script>

<div class="editor" bind:this={host}></div>

<style>
  .editor {
    max-width: var(--measure);
    min-height: 12rem;
    border-top: 1px solid var(--rule);
    border-bottom: 1px solid var(--rule);
  }
</style>
