<script lang="ts">
  // One note in a list. Click it to open it in the side panel. With `triage`, the
  // row also sorts the note: type (the blaze), rename, keep, done, archive, inbox, trash.
  import type { Hit, Kind, Status } from './api';
  import { age, highlight, repoName } from './format';
  import Icon, { type IconName } from './Icon.svelte';
  import KindMenu from './KindMenu.svelte';
  import { KEYS } from './shortcuts';
  import Stones from './Stones.svelte';
  import { fail, peek, peeked, selection } from './state.svelte';
  import { tip } from './tip';
  import { moveNote, patchNote, trashHit } from './triage';
  import type { Snippet } from 'svelte';

  let {
    hit = $bindable(),
    actions,
    link = true,
    triage = false,
    keeps = () => true,
    onremove,
  }: {
    hit: Hit;
    actions?: Snippet<[Hit]>;
    link?: boolean;
    triage?: boolean;
    /** Whether this list still shows the note after a change. */
    keeps?: (h: Hit) => boolean;
    onremove?: (h: Hit) => void;
  } = $props();

  let menu = $state(false);
  let renaming = $state(false);
  let draft = $state('');

  const kindLabels: Record<Kind, string> = { note: 'Note', snippet: 'Snippet', idea: 'Idea', fix: 'Fix', todo: 'To do' };
  const moves: Record<Status, { icon: IconName; label: string; key: string }> = {
    active: { icon: 'keep', label: 'Keep', key: KEYS.keep },
    done: { icon: 'check', label: 'Done', key: KEYS.done },
    archived: { icon: 'archive', label: 'Archive', key: KEYS.archive },
    inbox: { icon: 'inbox', label: 'Back to inbox', key: KEYS.inbox },
  };
  const order: Status[] = ['active', 'done', 'archived', 'inbox'];

  const open = $derived(peeked() === hit.id);

  function openHere(e: MouseEvent) {
    if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    e.preventDefault();
    selection.id = hit.id;
    peek(hit.id);
  }

  function leaveIfGone() {
    if (!keeps(hit)) onremove?.(hit);
  }

  function move(status: Status) {
    const before = hit.status;
    hit.status = status;
    leaveIfGone();
    moveNote(hit, status, before).catch((e) => {
      hit.status = before;
      fail(e);
    });
  }

  function setKind(k: Kind) {
    menu = false;
    if (k === hit.kind) return;
    const before = hit.kind;
    hit.kind = k;
    leaveIfGone();
    patchNote(hit.id, { kind: k }).catch((e) => {
      hit.kind = before;
      fail(e);
    });
  }

  function startRename() {
    draft = hit.title;
    renaming = true;
  }

  function finishRename(save: boolean) {
    if (!renaming) return;
    renaming = false;
    const title = draft.trim();
    if (!save || !title || title === hit.title) return;
    const before = hit.title;
    hit.title = title;
    patchNote(hit.id, { title }).catch((e) => {
      hit.title = before;
      fail(e);
    });
  }

  function trash() {
    onremove?.(hit);
    trashHit(hit).catch(fail);
  }

  function focusInput(el: HTMLInputElement) {
    el.focus();
    el.select();
  }
</script>

<li class="row" class:open class:selected={selection.id === hit.id} data-row={hit.id}>
  <div class="hit">
    {#if triage}
      <button class="blaze-btn" data-act="kind" aria-label="Type: {kindLabels[hit.kind]}" use:tip={{ label: `Type: ${kindLabels[hit.kind]}`, key: KEYS.kind }}
        aria-haspopup="menu" aria-expanded={menu} onclick={() => (menu = !menu)}>
        <span class="blaze {hit.kind}"></span>
      </button>
      {#if menu}<KindMenu current={hit.kind} onpick={setKind} onclose={() => (menu = false)} />{/if}
    {:else}
      <span class="blaze {hit.kind}" title={kindLabels[hit.kind]}></span>
    {/if}
    <span class="text">
      {#if renaming}
        <input
          class="rename"
          bind:value={draft}
          aria-label="Title"
          use:focusInput
          onblur={() => finishRename(true)}
          onkeydown={(e) => {
            if (e.key === 'Enter') finishRename(true);
            else if (e.key === 'Escape') finishRename(false);
            else return;
            e.preventDefault();
            e.stopPropagation();
          }}
        />
      {:else if link}
        <a class="title open-link" href="#/note/{hit.id}" onclick={openHere}>{hit.title}</a>
      {:else}
        <span class="title">{hit.title}</span>
      {/if}
      {#if hit.snippet}
        <span class="snippet">{@html highlight(hit.snippet)}</span>
      {/if}
      <span class="meta">
        {#each hit.tags.slice(0, 4) as tag (tag)}<span>#{tag}</span>{/each}
        {#if hit.source_domain}<span>{hit.source_domain}</span>
        {:else if hit.source_repo}<span>{repoName(hit.source_repo)}</span>{/if}
        {#if hit.status !== 'inbox' && hit.status !== 'active'}<span>{hit.status}</span>{/if}
        <time datetime={hit.created}>{age(hit.created)}</time>
      </span>
    </span>
    <Stones level={hit.priority} />
  </div>
  {#if triage}
    <div class="actions">
      <button class="icon-btn" data-act="rename" use:tip={{ label: 'Rename', key: KEYS.rename }} onclick={startRename}>
        <Icon name="pencil" />
      </button>
      {#each order.filter((s) => s !== hit.status) as s (s)}
        <button class="icon-btn" data-act={s} use:tip={{ label: moves[s].label, key: moves[s].key }} onclick={() => move(s)}>
          <Icon name={moves[s].icon} />
        </button>
      {/each}
      <button class="icon-btn danger" data-act="trash" use:tip={{ label: 'Move to trash', key: KEYS.trash }} onclick={trash}>
        <Icon name="trash" />
      </button>
    </div>
  {:else if actions}
    <div class="actions shown">{@render actions(hit)}</div>
  {/if}
</li>

<style>
  .row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 0.5rem;
    border-bottom: 1px solid var(--rule);
    padding-right: 0.25rem;
  }
  .row.selected {
    background: color-mix(in srgb, var(--sunk) 60%, transparent);
  }
  .row.open {
    background: var(--sunk);
    box-shadow: inset 3px 0 0 var(--accent);
  }
  .hit {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: flex-start;
    gap: 0.75rem;
    padding: 0.7rem 0.25rem 0.6rem 0.5rem;
  }
  /* The title link covers the whole row; buttons sit above it. */
  .open-link {
    color: inherit;
    text-decoration: none;
  }
  .open-link::after {
    content: '';
    position: absolute;
    inset: 0;
  }
  .open-link:focus-visible {
    outline: none;
  }
  .open-link:focus-visible::after {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  .row:hover .open-link {
    text-decoration: underline;
    text-decoration-color: var(--rule);
  }
  .blaze-btn,
  .actions,
  .rename {
    position: relative;
    z-index: 1;
  }
  .blaze-btn {
    display: grid;
    place-items: center;
    width: 1.25rem;
    height: 1.6rem;
    margin: -0.15rem -0.35rem 0;
    padding: 0;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    cursor: pointer;
  }
  .blaze-btn:hover {
    background: var(--page);
    box-shadow: 0 0 0 1px var(--rule);
  }
  .blaze {
    margin-top: 0.15rem;
  }
  .blaze-btn .blaze {
    margin: 0;
  }
  .text {
    flex: 1;
    min-width: 0;
    display: grid;
    gap: 0.15rem;
  }
  .title {
    font-weight: 650;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .rename {
    font-weight: 650;
    border: 0;
    border-bottom: 2px solid var(--accent);
    background: transparent;
    padding: 0;
    outline: none;
  }
  .snippet {
    color: var(--muted);
    font-size: 0.875rem;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 0.15rem 0.75rem;
    font-size: 0.8125rem;
    color: var(--muted);
  }
  .actions {
    display: flex;
    gap: 0.1rem;
    flex: none;
  }
  /* Icons appear on the row you're pointing at or have selected. */
  @media (hover: hover) {
    .actions:not(.shown) {
      opacity: 0;
    }
    .row:hover .actions,
    .row:focus-within .actions,
    .row.selected .actions,
    .row.open .actions {
      opacity: 1;
    }
  }
  @media (max-width: 640px) {
    .row {
      flex-wrap: wrap;
      gap: 0;
    }
    .actions {
      width: 100%;
      justify-content: flex-end;
      padding: 0 0 0.35rem;
    }
  }
</style>
