// Sorting notes from a list: keep, done, archive, back to inbox, trash, type, title.

import { api, type Hit, type NotePatch, type Status } from './api';
import { openNotes } from './autosave.svelte';
import { changed, fail, peek, peeked, toast, trashNote } from './state.svelte';

const verbs: Record<Status, string> = { active: 'Kept', done: 'Done', archived: 'Archived', inbox: 'Back in inbox' };

/** Change a note. If it's open in the side panel, the change goes through the panel's saver. */
export async function patchNote(id: string, patch: NotePatch) {
  const open = openNotes.get(id);
  if (open) return open(patch);
  await api.update(id, patch);
  changed();
}

/** Set a note's status, with Undo back to what it was. */
export async function moveNote(hit: Hit, status: Status, before: Status) {
  await patchNote(hit.id, { status });
  toast(`${verbs[status]}: ${hit.title}`, {
    action: { label: 'Undo', run: () => void patchNote(hit.id, { status: before }).catch(fail) },
  });
}

/** Move to the trash, with Undo. Closes the side panel if it shows this note. */
export async function trashHit(hit: Hit) {
  await openNotes.get(hit.id)?.({});
  if (peeked() === hit.id) peek(null);
  await trashNote(hit.id, hit.title, api);
}
