import DOMPurify from 'dompurify';
import { marked } from 'marked';

export function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!);
}

/** Search excerpt with the server's \u0001…\u0002 markers turned into <mark>. */
export function highlight(snippet: string): string {
  return escapeHtml(snippet.replace(/\s+/g, ' ').replace(/\[\[|\]\]/g, ''))
    .replace(/\u0001/g, '<mark>')
    .replace(/\u0002/g, '</mark>');
}

/** "now", "5m", "3h", "2d", "3w", or a date. */
export function age(iso: string): string {
  const secs = Math.max(0, (Date.now() - Date.parse(iso)) / 1000);
  if (secs < 60) return 'now';
  if (secs < 3600) return `${Math.floor(secs / 60)}m`;
  if (secs < 86400) return `${Math.floor(secs / 3600)}h`;
  if (secs < 14 * 86400) return `${Math.floor(secs / 86400)}d`;
  if (secs < 90 * 86400) return `${Math.floor(secs / (7 * 86400))}w`;
  return new Date(iso).toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
}

export function longDate(iso: string): string {
  return new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
}

export function shortDate(day: string): string {
  return new Date(day + 'T00:00:00').toLocaleDateString(undefined, { weekday: 'short', month: 'short', day: 'numeric' });
}

export function repoName(repo: string): string {
  return repo.split(/[\\/]/).filter(Boolean).pop() ?? repo;
}

/**
 * Render a note body: Markdown, with [[wikilinks]] pointing at the linked note
 * (or, if it doesn't exist yet, at "create it"). Sanitized.
 */
export function renderMarkdown(body: string, links: { target: string; id: string | null }[]): string {
  const byTarget = new Map(links.map((l) => [l.target.toLowerCase(), l.id]));
  const withLinks = body.replace(/\[\[([^\[\]|#]+)(?:#[^\[\]|]*)?(?:\|([^\[\]]*))?\]\]/g, (_, target: string, label?: string) => {
    const t = target.trim();
    const id = byTarget.get(t.toLowerCase());
    const text = escapeHtml(label?.trim() || t);
    return id
      ? `<a class="wikilink" href="#/note/${encodeURIComponent(id)}">${text}</a>`
      : `<a class="wikilink missing" href="#/new?title=${encodeURIComponent(t)}" title="Not written yet — create it">${text}</a>`;
  });
  const html = marked.parse(withLinks, { async: false, gfm: true, breaks: true }) as string;
  return DOMPurify.sanitize(html, { ADD_ATTR: ['target'] });
}

/** Tags written inline as #tag, as the core reads them. */
export function inlineTags(text: string): string[] {
  const out = new Set<string>();
  for (const m of text.matchAll(/(?:^|\s)#(\p{Alphabetic}[\p{Alphabetic}\p{N}_/-]*)/gu)) out.add(m[1].toLowerCase());
  return [...out];
}
