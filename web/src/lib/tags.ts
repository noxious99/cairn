// Existing tags, for suggestions while typing #tag. Kept until notes change.

import type { TagCount } from './api';
import { store } from './store';

let cache: Promise<TagCount[]> | null = null;

/** Your tags, most used first. */
export function knownTags(): Promise<TagCount[]> {
  return (cache ??= store.tags().catch(() => []));
}

/** Notes changed; count tags again next time. */
export function forgetTags() {
  cache = null;
}

/** Tags starting with what was typed first, then ones containing it; most used first within each. */
export function matchTags(tags: TagCount[], typed: string, limit = 8): TagCount[] {
  const q = typed.toLowerCase();
  const starts = tags.filter((t) => t.tag.startsWith(q));
  const contains = q ? tags.filter((t) => !t.tag.startsWith(q) && t.tag.includes(q)) : [];
  return [...starts, ...contains].slice(0, limit);
}

/** Characters allowed in a tag after the leading letter (same as the server's). */
export const TAG_CHARS = /^[\p{Alphabetic}\p{N}_/-]*$/u;

/**
 * If the caret sits in a `#tag` being typed, where it starts and what's typed so far.
 * A tag starts at the beginning of the text or after whitespace.
 */
export function tagAtCaret(text: string, caret: number): { start: number; typed: string } | null {
  const m = text.slice(0, caret).match(/(?:^|\s)#([\p{Alphabetic}\p{N}_/-]*)$/u);
  if (!m) return null;
  const typed = m[1];
  if (typed && !/^\p{Alphabetic}/u.test(typed)) return null; // #123 is not a tag
  return { start: caret - typed.length - 1, typed };
}
