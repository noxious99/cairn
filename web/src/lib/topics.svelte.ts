// Topics (tags added to notes as chips) and their groups, shared by the rail's
// tree, the topic picker and the Topics page. Reloaded whenever notes change.

import { api, type Topics } from './api';

// The last topics seen are kept on the device, so the menu's tree shows at once
// and is refreshed when the server answers.
const KEY = 'cairn.topics';

function remembered(): Topics | null {
  try {
    const raw = localStorage.getItem(KEY);
    return raw ? (JSON.parse(raw) as Topics) : null;
  } catch {
    return null;
  }
}

const start = remembered();

export const topics = $state<{ data: Topics; loaded: boolean; error: string | null }>({
  data: start ?? { groups: [], ungrouped: [], hashtags: [] },
  loaded: start !== null,
  error: null,
});

let loading: Promise<void> | null = null;

export function loadTopics(): Promise<void> {
  loading ??= api
    .topics()
    .then((t) => {
      topics.data = t;
      topics.loaded = true;
      topics.error = null;
      try {
        localStorage.setItem(KEY, JSON.stringify(t));
      } catch {
        /* no storage: loads fresh each time */
      }
    })
    .catch((e) => {
      topics.error = e instanceof Error ? e.message : String(e);
    })
    .finally(() => (loading = null));
  return loading;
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
