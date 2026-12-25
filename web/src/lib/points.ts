// What can be done with a study point, wherever it's listed.

import type { Point } from './api';
import { fail, toast } from './state.svelte';
import { store } from './store';

const undo = (label: string, run: () => Promise<unknown>) => ({ label, run: () => void run().catch(fail) });

export async function gotIt(p: Point) {
  await store.editPoint(p.id, { status: 'done' });
  toast(`Got it: ${p.label}`, { action: undo('Undo', () => store.putBack(p)) });
}

export async function reopen(p: Point) {
  await store.editPoint(p.id, { status: 'open' });
}

export async function remove(p: Point) {
  await store.removePoint(p.id);
  toast(`Deleted: ${p.label}`, { action: undo('Undo', () => store.putBack(p)) });
}

/**
 * Put a point under another subject ('' for none). Others from the same page or
 * document were probably filed wrong the same way, so offer to move them too.
 */
export async function move(p: Point, subject: string) {
  if (subject === (p.subject ?? '')) return;
  const others = p.key
    ? (await store.points()).filter((o) => o.id !== p.id && o.status === 'open' && o.key === p.key && o.subject === p.subject)
    : [];
  await store.refile(p.id, subject, false);
  const to = subject ? `#${subject}` : 'no subject';
  if (!others.length) return toast(`Moved to ${to}`);
  toast(`Moved to ${to}`, {
    action: undo(others.length === 1 ? 'Move the other one from there too' : `Move the ${others.length} others from there too`, () =>
      store.refile(others[0].id, subject, true),
    ),
  });
}
