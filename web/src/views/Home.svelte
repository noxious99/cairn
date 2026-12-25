<script lang="ts">
  // Home: write something, see what's waiting (inbox to sort, notes back for
  // review), pick up what's on the Shelf, and watch today's cairn grow.
  // Ctrl+V with nothing focused puts the clipboard on the Shelf.
  import { api, type Hit, type Point, type Today } from '../lib/api';
  import CairnToday from '../lib/CairnToday.svelte';
  import Capture from '../lib/Capture.svelte';
  import { age } from '../lib/format';
  import NoteRow from '../lib/NoteRow.svelte';
  import { copy, domain, label, open, put, saveAsNote, shelf, splitLink } from '../lib/shelf.svelte';
  import { typingIn } from '../lib/shortcuts';
  import Skeleton from '../lib/Skeleton.svelte';
  import { counts, fail, session } from '../lib/state.svelte';
  import { store } from '../lib/store';

  let inbox = $state<Hit[] | null>(null);
  let due = $state<Hit[] | null>(null);
  let recent = $state<Hit[] | null>(null);
  let study = $state<Point[] | null>(null);
  let today = $state<Today | null>(null);

  $effect(() => {
    void counts.version;
    store.search('is:inbox', 'recent', 200).then((h) => (inbox = h), fail);
    store.review(20).then((h) => (due = h), () => (due = []));
    store.search('', 'recent', 8).then((h) => (recent = h), () => (recent = []));
    store.points().then((p) => (study = p.filter((x) => x.ready)), () => (study = []));
    // Counted by the server, so ask once the changes have got there.
    const timer = setTimeout(() => api.today().then((t) => (today = t), () => (today ??= { sorted: 0, reviewed: 0 })), today ? 1500 : 0);
    return () => clearTimeout(timer);
  });

  const hello = $derived.by(() => {
    const h = new Date().getHours();
    const part = h < 5 ? 'Still up' : h < 12 ? 'Morning' : h < 18 ? 'Afternoon' : 'Evening';
    return `${part}, ${session.user?.username ?? ''}`;
  });

  const fromOthers = $derived(shelf.items.filter((i) => !i.mine).length);
  const summary = $derived.by(() => {
    const parts: string[] = [];
    if (counts.inbox) parts.push(`${counts.inbox} ${counts.inbox === 1 ? 'note is' : 'notes are'} waiting to be sorted`);
    if (counts.due) parts.push(`${counts.due} ${counts.due === 1 ? 'is' : 'are'} back for review`);
    if (counts.study) parts.push(`${counts.study} ${counts.study === 1 ? 'point is' : 'points are'} waiting to be studied`);
    let text = parts.length ? list(parts) + '.' : 'Nothing is waiting for you. Write something down.';
    if (fromOthers) text += ` ${fromOthers === 1 ? 'One thing is' : `${fromOthers} things are`} on your Shelf from another device.`;
    return text[0].toUpperCase() + text.slice(1);
  });

  function list(parts: string[]): string {
    return parts.length < 3 ? parts.join(' and ') : `${parts.slice(0, -1).join(', ')} and ${parts.at(-1)}`;
  }

  const oldest = $derived(inbox?.length ? inbox[inbox.length - 1] : null);
  const firstDue = $derived(due?.[0] ?? null);
  const kindLabel: Record<string, string> = { note: 'note', snippet: 'snippet', idea: 'idea', fix: 'fix', todo: 'to do' };

  function onpaste(e: ClipboardEvent) {
    if (typingIn(e.target)) return;
    const text = e.clipboardData?.getData('text') ?? '';
    if (!text.trim()) return;
    e.preventDefault();
    void put(splitLink(text));
  }
</script>

<svelte:window {onpaste} />

<section class="view wide home">
  <div class="work">
    <header class="hello">
      <h1>{hello}</h1>
      <p class="muted">{summary}</p>
    </header>

    <Capture shelf />

    <div class="next">
      <section class="tile">
        <header>
          <span class="num">{counts.inbox}</span>
          <div>
            <h2>Inbox</h2>
            <p class="small muted">
              {#if inbox === null}New notes to sort{:else if oldest}New notes to sort, the oldest saved {age(oldest.created)} ago{:else}Nothing new to sort{/if}
            </p>
          </div>
        </header>
        <div class="preview">
          {#if inbox === null}
            <Skeleton rows={3} label="Loading the inbox" />
          {:else}
            <ul>
              {#each inbox.slice(0, 3) as n (n.id)}
                <li><span class="blaze {n.kind}"></span><a href="#/inbox?note={n.id}">{n.title}</a><span class="small muted">{age(n.created)}</span></li>
              {/each}
            </ul>
          {/if}
        </div>
        <a class="btn go" href="#/inbox" aria-disabled={!counts.inbox}>Sort inbox</a>
      </section>

      <section class="tile">
        <header>
          <span class="num">{counts.due}</span>
          <div>
            <h2>Review</h2>
            <p class="small muted">{counts.due ? 'Notes back today, so they get read again' : 'Nothing back today'}</p>
          </div>
        </header>
        <div class="preview">
          {#if due === null}
            <Skeleton rows={2} label="Loading the review queue" />
          {:else if firstDue}
            <div class="first">
              <p class="t"><span class="blaze {firstDue.kind}"></span>{firstDue.title}</p>
              <p class="small muted">A {kindLabel[firstDue.kind]} saved {age(firstDue.created)} ago{firstDue.source_domain ? ` from ${firstDue.source_domain}` : ''}{due.length > 1 ? `, first of ${counts.due}` : ''}</p>
            </div>
          {:else}
            <p class="small muted">Notes come back 3 days after you save them, then 7, 21 and 60 days if you snooze them.</p>
          {/if}
        </div>
        <a class="btn go" href="#/review" aria-disabled={!counts.due}>Start review</a>
      </section>

      <section class="tile">
        <header>
          <span class="num">{counts.study}</span>
          <div>
            <h2>Study</h2>
            <p class="small muted">{counts.study ? 'Points you wanted to look at again' : 'No points to study now'}</p>
          </div>
        </header>
        <div class="preview">
          {#if study === null}
            <Skeleton rows={3} label="Loading study points" />
          {:else if study.length}
            <ul>
              {#each study.slice(0, 3) as p (p.id)}
                <li><a href="#/study">{p.label}</a>{#if p.subject}<span class="small muted">#{p.subject}</span>{/if}</li>
              {/each}
            </ul>
          {:else}
            <p class="small muted">While reading, save a line to come back to: Ctrl Shift Space in the desktop app, or the Study page.</p>
          {/if}
        </div>
        <a class="btn go" href={counts.study ? '#/study/now' : '#/study'}>{counts.study ? 'Study' : 'Open Study'}</a>
      </section>
    </div>

    <section class="recent">
      <header class="row-head">
        <h2>Recent</h2>
        <a class="small" href="#/all">All notes</a>
      </header>
      {#if recent === null}
        <Skeleton rows={5} label="Loading recent notes" />
      {:else if recent.length === 0}
        <p class="empty">Notes you save show up here.</p>
      {:else}
        <ul class="list">
          {#each recent as hit, i (hit.id)}
            <NoteRow bind:hit={recent[i]} />
          {/each}
        </ul>
      {/if}
    </section>
  </div>

  <aside class="side">
    <CairnToday sorted={today?.sorted ?? 0} reviewed={today?.reviewed ?? 0} loading={today === null} />

    <section class="shelf">
      <header class="row-head">
        <h2>Shelf</h2>
        <a class="small" href="#/shelf">Open Shelf</a>
      </header>
      {#if !shelf.loaded}
        <Skeleton rows={2} label="Loading the Shelf" />
      {:else if shelf.items.length === 0}
        <p class="small muted">Empty. Press Ctrl V on this page, or share a link to Cairn on your phone, to put something here.</p>
      {:else}
        <ul>
          {#each shelf.items.slice(0, 3) as item (item.id)}
            <li>
              <p class="t">{label(item)}</p>
              <p class="small muted">{[domain(item.url) ?? (item.url ? null : 'text'), item.mine ? 'from here' : `from ${item.from ?? 'another device'}`, age(item.created)].filter(Boolean).join(', ')}</p>
              <div class="acts">
                {#if item.url}
                  <button class="btn primary" onclick={() => open(item)}>Open</button>
                  <button class="btn" onclick={() => copy(item)}>Copy</button>
                {:else}
                  <button class="btn primary" onclick={() => copy(item)}>Copy</button>
                  <button class="btn" onclick={() => saveAsNote(item)}>Save as note</button>
                {/if}
              </div>
            </li>
          {/each}
        </ul>
        {#if shelf.items.length > 3}<a class="small" href="#/shelf">{shelf.items.length - 3} more on the Shelf</a>{/if}
      {/if}
    </section>
  </aside>
</section>

<style>
  .home {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 20rem;
    gap: 1.75rem;
    align-items: start;
  }
  .work {
    display: grid;
    gap: 1.6rem;
    min-width: 0;
  }
  .hello h1 {
    font-size: 2.75rem;
  }
  .hello p {
    margin: 0.35rem 0 0;
    max-width: 62ch;
  }
  .next {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(16rem, 1fr));
    gap: 1rem;
  }
  .tile {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    padding: 1rem 1.1rem 1.1rem;
    border: 1px solid var(--rule);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }
  .tile header {
    display: flex;
    align-items: center;
    gap: 0.9rem;
  }
  .num {
    font-family: var(--display);
    font-weight: 700;
    font-size: 2.75rem;
    line-height: 1;
    min-width: 2ch;
    font-variant-numeric: tabular-nums;
  }
  .tile p {
    margin: 0.1rem 0 0;
  }
  .preview {
    min-width: 0;
  }
  .preview ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.4rem;
  }
  .preview li {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    font-size: 0.9375rem;
  }
  .preview li a {
    flex: 1;
    min-width: 0;
    color: var(--ink);
    text-decoration: none;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .preview li a:hover {
    text-decoration: underline;
  }
  .first {
    border-left: 3px solid var(--rule);
    padding-left: 0.75rem;
  }
  .t {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin: 0;
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .go {
    margin-top: auto;
    align-self: flex-start;
    background: var(--ink);
    border-color: var(--ink);
    color: var(--page);
  }
  .go[aria-disabled='true'] {
    background: transparent;
    border-color: var(--rule);
    color: var(--muted);
  }
  .row-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    padding-bottom: 0.4rem;
  }
  .row-head a {
    color: var(--muted);
  }
  .recent :global(.list) {
    max-width: none;
  }
  .side {
    display: grid;
    gap: 1.1rem;
    position: sticky;
    top: 4.5rem;
  }
  .shelf {
    padding: 0.9rem 1rem 1rem;
    border: 1px solid var(--rule);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }
  .shelf h2 {
    font-size: 1.5rem;
  }
  .shelf ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .shelf li {
    display: grid;
    gap: 0.3rem;
    padding: 0.65rem 0;
    border-top: 1px solid var(--rule);
  }
  .shelf li .t {
    display: block;
    white-space: nowrap;
    font-size: 0.9375rem;
  }
  .shelf p {
    margin: 0;
  }
  .acts {
    display: flex;
    gap: 0.35rem;
    margin-top: 0.15rem;
  }
  @media (max-width: 1100px) {
    /* One column: the Shelf comes before Recent, so it's in reach on a phone. */
    .home {
      grid-template-columns: minmax(0, 1fr);
    }
    .work {
      display: contents;
    }
    .recent {
      order: 2;
    }
    .side {
      position: static;
      grid-template-columns: repeat(auto-fit, minmax(16rem, 1fr));
      align-items: start;
    }
  }
  @media (max-width: 640px) {
    .hello h1 {
      font-size: 2.1rem;
    }
    .next {
      grid-template-columns: repeat(3, 1fr);
      gap: 0.5rem;
    }
    .tile {
      padding: 0.7rem;
      gap: 0.5rem;
    }
    .tile header {
      display: grid;
      gap: 0.2rem;
    }
    .preview,
    .tile p {
      display: none;
    }
    .go {
      align-self: stretch;
      justify-content: center;
      padding-inline: 0.3em;
    }
    .side {
      grid-template-columns: 1fr;
    }
    .side :global(.today) {
      display: none;
    }
  }
</style>
