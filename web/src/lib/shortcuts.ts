// Every keyboard shortcut in one place: the handlers read keys from here, buttons
// show them in their tooltips, and `?` lists them all.

export const KEYS = {
  search: '/',
  newNote: 'n',
  help: '?',
  up: 'ArrowUp',
  down: 'ArrowDown',
  open: 'Enter',
  full: 'f',
  close: 'Escape',
  edit: 'e',
  keep: 'k',
  done: 'd',
  archive: 'a',
  inbox: 'i',
  trash: 'x',
  kind: 't',
  rename: 'r',
  snooze: 's',
  skip: 'n',
} as const;

export type Action = keyof typeof KEYS;

/** `g` then a letter: go to a page. */
export const GO: Record<string, { hash: string; label: string }> = {
  h: { hash: '#/home', label: 'Home' },
  i: { hash: '#/inbox', label: 'Inbox' },
  r: { hash: '#/review', label: 'Review' },
  u: { hash: '#/study', label: 'Study' },
  s: { hash: '#/shelf', label: 'Shelf' },
  a: { hash: '#/all', label: 'All notes' },
  g: { hash: '#/graph', label: 'Graph' },
  t: { hash: '#/tags', label: 'Topics' },
};

const names: Record<string, string> = { ArrowUp: '↑', ArrowDown: '↓', Enter: 'Enter', Escape: 'Esc' };

/** How a key is written on screen. */
export function keyLabel(key: string): string {
  return names[key] ?? key.toUpperCase();
}

export const SHEET: { title: string; rows: [string[], string][] }[] = [
  {
    title: 'Anywhere',
    rows: [
      [[KEYS.search], 'Search'],
      [[KEYS.newNote], 'New note'],
      [[KEYS.help], 'Show these shortcuts'],
      ...Object.entries(GO).map(([k, g]): [string[], string] => [['g', k], `Go to ${g.label}`]),
    ],
  },
  {
    title: 'Lists',
    rows: [
      [[KEYS.up, KEYS.down], 'Move through notes'],
      [[KEYS.open], 'Open in the side panel'],
      [['Shift', KEYS.open], 'Open full page'],
      [[KEYS.keep], 'Keep (out of the inbox)'],
      [[KEYS.done], 'Done'],
      [[KEYS.archive], 'Archive'],
      [[KEYS.inbox], 'Back to inbox'],
      [[KEYS.trash], 'Move to trash'],
      [[KEYS.kind], 'Change type (then 1–5)'],
      [[KEYS.rename], 'Rename'],
    ],
  },
  {
    title: 'Open note',
    rows: [
      [[KEYS.edit], 'Edit'],
      [[KEYS.close], 'Stop editing, then close'],
      [[KEYS.full], 'Full page'],
    ],
  },
  {
    title: 'Review',
    rows: [
      [['d'], 'Done'],
      [['s'], 'Snooze'],
      [['k'], 'Keep'],
      [['a'], 'Archive'],
      [['x'], 'Move to trash'],
      [['o'], 'Open'],
      [['n'], 'Skip'],
    ],
  },
  {
    title: 'Studying',
    rows: [
      [['g'], 'Got it'],
      [['n'], 'Not yet (back tomorrow, then later)'],
      [['w'], 'Write the answer'],
      [['s'], 'Skip'],
    ],
  },
];

/** Focus is somewhere that takes typing, so single-letter shortcuts must not fire. */
export function typingIn(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  return (
    el instanceof HTMLInputElement ||
    el instanceof HTMLTextAreaElement ||
    el instanceof HTMLSelectElement ||
    !!el?.isContentEditable
  );
}
