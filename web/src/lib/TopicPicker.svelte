<script lang="ts">
  // A note's topics as chips: × removes one, the field adds one (matching topics
  // are offered as you type; Enter, Tab or comma adds; Backspace on an empty
  // field removes the last). Hashtags written in `text` are offered as topics
  // with one click, but never become topics by themselves.
  import { inlineTags } from './format';
  import { allTopics, cleanTopic, groupOf, loadTopics, topics } from './topics.svelte';

  let {
    tags = $bindable([]),
    text = '',
    onchange,
    label = 'Topics',
  }: {
    tags?: string[];
    /** The note's text, for suggesting the hashtags written in it. */
    text?: string;
    onchange?: (tags: string[]) => void;
    label?: string;
  } = $props();

  let draft = $state('');
  let open = $state(false);
  let index = $state(0);
  let field: HTMLInputElement;
  const listId = `topics-${Math.random().toString(36).slice(2, 8)}`;

  $effect(() => {
    if (!topics.loaded) void loadTopics();
  });

  const matches = $derived.by(() => {
    const typed = cleanTopic(draft);
    return allTopics()
      .filter((t) => !tags.includes(t.tag) && (!typed || t.tag.includes(typed)))
      .sort((a, b) => Number(b.tag.startsWith(typed)) - Number(a.tag.startsWith(typed)))
      .slice(0, 8);
  });
  const fromText = $derived(inlineTags(text).filter((t) => !tags.includes(t)).slice(0, 5));

  function set(next: string[]) {
    tags = next;
    onchange?.(next);
  }

  function add(raw: string) {
    const tag = cleanTopic(raw);
    if (tag && !tags.includes(tag)) set([...tags, tag]);
    draft = '';
    index = 0;
  }

  function remove(tag: string) {
    set(tags.filter((t) => t !== tag));
  }

  function keydown(e: KeyboardEvent) {
    const n = matches.length;
    if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && n) {
      e.preventDefault();
      open = true;
      index = (index + (e.key === 'ArrowDown' ? 1 : n - 1)) % n;
    } else if (e.key === 'Enter' || e.key === 'Tab' || e.key === ',') {
      const pick = open && n && draft ? matches[index]?.tag : null;
      const value = pick ?? draft;
      if (!value.trim()) return; // let Tab move on
      e.preventDefault();
      add(value);
    } else if (e.key === 'Backspace' && !draft && tags.length) {
      remove(tags[tags.length - 1]);
    } else if (e.key === 'Escape' && open) {
      e.stopPropagation();
      open = false;
    }
  }
</script>

<div class="picker">
  <ul class="chips" aria-label={label}>
    {#each tags as tag (tag)}
      <li class="chip" title={groupOf(tag) ? `In ${groupOf(tag)}` : 'Not in a group yet'}>
        <span>#{tag}</span>
        <button type="button" aria-label="Remove {tag}" onclick={() => remove(tag)}>×</button>
      </li>
    {/each}
    <li class="add">
      <input
        bind:this={field}
        bind:value={draft}
        placeholder={tags.length ? 'Add a topic' : '+ topic'}
        aria-label="Add a topic"
        role="combobox"
        aria-expanded={open && matches.length > 0}
        aria-controls={listId}
        aria-autocomplete="list"
        onfocus={() => (open = true)}
        onblur={() => {
          open = false;
          if (draft.trim()) add(draft);
        }}
        oninput={() => {
          open = true;
          index = 0;
        }}
        onkeydown={keydown}
      />
      {#if open && matches.length}
        <ul class="menu" id={listId} role="listbox">
          {#each matches as m, i (m.tag)}
            <li
              role="option"
              aria-selected={i === index}
              onmousedown={(e) => {
                e.preventDefault();
                add(m.tag);
                field.focus();
              }}
            >
              <span>#{m.tag}</span><span class="muted small">{groupOf(m.tag) ?? ''} {m.count}</span>
            </li>
          {/each}
        </ul>
      {/if}
    </li>
  </ul>
  {#if fromText.length}
    <p class="suggest small">
      <span class="muted">From the text</span>
      {#each fromText as t (t)}
        <button type="button" onclick={() => add(t)}>+ {t}</button>
      {/each}
    </p>
  {/if}
</div>

<style>
  .picker {
    display: grid;
    gap: 0.4rem;
  }
  .chips {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.35rem;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 0.2rem;
    padding: 0.1rem 0.25rem 0.05rem 0.6rem;
    border-radius: 999px;
    background: color-mix(in srgb, var(--accent) 22%, var(--surface));
    color: var(--ink);
    font-size: 0.8125rem;
    font-weight: 600;
  }
  .chip button {
    border: 0;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    font-size: 1rem;
    line-height: 1;
    padding: 0 0.25rem;
    border-radius: 999px;
  }
  .chip button:hover {
    color: var(--ink);
  }
  .add {
    position: relative;
    flex: 1 1 7rem;
    min-width: 7rem;
  }
  .add input {
    width: 100%;
    border: 1px dashed var(--rule);
    border-radius: 999px;
    background: transparent;
    padding: 0.15rem 0.65rem 0.05rem;
    font-size: 0.8125rem;
  }
  .add input:focus {
    outline: none;
    border-style: solid;
    border-color: var(--accent);
  }
  .menu {
    position: absolute;
    z-index: 30;
    top: calc(100% + 0.25rem);
    left: 0;
    min-width: 14rem;
    list-style: none;
    margin: 0;
    padding: 0.25rem;
    background: var(--raised);
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.18);
  }
  .menu li {
    display: flex;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.3rem 0.5rem 0.2rem;
    border-radius: calc(var(--radius) - 2px);
    font-size: 0.875rem;
    font-weight: 600;
    cursor: pointer;
  }
  .menu li[aria-selected='true'] {
    background: var(--ink);
    color: var(--page);
  }
  .menu li[aria-selected='true'] .muted {
    color: inherit;
    opacity: 0.75;
  }
  .suggest {
    margin: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.35rem;
  }
  .suggest button {
    border: 1px solid var(--rule);
    background: transparent;
    border-radius: 999px;
    padding: 0.05rem 0.6rem 0;
    font-size: 0.8125rem;
    cursor: pointer;
  }
  .suggest button:hover {
    border-color: var(--muted);
  }
</style>
