// Existing tags, for suggestions while typing #tag. Fetched once and reused until
// notes change (or a minute passes).

import { api, type TagCount } from './api';

const FRESH_MS = 60_000;
let cache: { at: number; tags: Promise<TagCount[]> } | null = null;

/** Your tags, most used first. */
export function knownTags(): Promise<TagCount[]> {
  if (!cache || Date.now() - cache.at > FRESH_MS) {
    cache = { at: Date.now(), tags: api.tags().catch(() => []) };
  }
  return cache.tags;
}

/** Notes changed; fetch tags again next time. */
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
export const TAG_CHARS = /^[\p{L}\p{N}_/-]*$/u;

/**
 * If the caret sits in a `#tag` being typed, where it starts and what's typed so far.
 * A tag starts at the beginning of the text or after whitespace.
 */
export function tagAtCaret(text: string, caret: number): { start: number; typed: string } | null {
  const m = text.slice(0, caret).match(/(?:^|\s)#([\p{L}\p{N}_/-]*)$/u);
  if (!m) return null;
  const typed = m[1];
  if (typed && !/^\p{L}/u.test(typed)) return null; // #123 is not a tag
  return { start: caret - typed.length - 1, typed };
}
