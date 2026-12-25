// Topics (tags added to notes as chips) and their groups, shared by the rail's
// tree, the topic picker and the Topics page. Reloaded whenever notes change.

import type { Topics } from './api';
import { store } from './store';

export const topics = $state<{ data: Topics; loaded: boolean }>({
  data: { groups: [], ungrouped: [], hashtags: [] },
  loaded: false,
});

export async function loadTopics(): Promise<void> {
  try {
    topics.data = await store.topics();
    topics.loaded = true;
  } catch {
    /* signed out meanwhile */
  }
}

/** Every topic, most used first. */
export function allTopics(): { tag: string; count: number }[] {
  return [...topics.data.groups.flatMap((g) => g.tags), ...topics.data.ungrouped].sort(
    (a, b) => b.count - a.count || a.tag.localeCompare(b.tag),
  );
}

/** The group a topic is in, if any. */
export function groupOf(tag: string): string | null {
  return topics.data.groups.find((g) => g.tags.some((t) => t.tag === tag))?.name ?? null;
}

/** How a group is written in a `group:` search. */
export function groupSlug(name: string): string {
  return name.trim().split(/\s+/).join('-').toLowerCase();
}

/** A topic as the server stores it: lower case, no #, spaces as -. */
export function cleanTopic(raw: string): string {
  return raw.trim().replace(/^#+/, '').replace(/[/-]+$/, '').split(/\s+/).join('-').toLowerCase();
}
