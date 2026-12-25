<script lang="ts">
  // A study point's subject as a chip. Click it to pick another topic, type a new
  // one, or take the subject away.
  import { allTopics, cleanTopic } from './topics.svelte';

  let { subject, onpick }: { subject?: string; onpick: (subject: string) => void } = $props();

  let open = $state(false);
  let draft = $state('');
  let index = $state(0);

  type Choice = { value: string; label: string; count?: number };
  const choices = $derived.by((): Choice[] => {
    const typed = cleanTopic(draft);
    const found: Choice[] = allTopics()
      .filter((t) => t.tag !== subject && (!typed || t.tag.includes(typed)))
      .sort((a, b) => Number(b.tag.startsWith(typed)) - Number(a.tag.startsWith(typed)))
      .slice(0, 8)
      .map((t) => ({ value: t.tag, label: `#${t.tag}`, count: t.count }));
    if (typed && typed !== subject && !found.some((c) => c.value === typed)) found.push({ value: typed, label: `New: #${typed}` });
    if (!typed && subject) found.push({ value: '', label: 'No subject' });
    return found;
  });

  function pick(value: string) {
    open = false;
    draft = '';
    onpick(value);
  }

  function keydown(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      if (choices.length) index = (index + (e.key === 'ArrowDown' ? 1 : choices.length - 1)) % choices.length;
    } else if (e.key === 'Enter' || e.key === 'Tab') {
      e.preventDefault();
      if (choices[index]) pick(choices[index].value);
    } else if (e.key === 'Escape') {
      open = false;
    }
  }
</script>

<span class="subject">
  {#if open}
    <!-- svelte-ignore a11y_autofocus -->
    <input
      bind:value={draft}
      autofocus
      placeholder="Subject"
      aria-label="Subject"
      oninput={() => (index = 0)}
      onkeydown={keydown}
      onblur={() => (open = false)}
    />
    <ul role="listbox" aria-label="Subjects">
      {#each choices as c, i (c.value)}
        <li
          role="option"
          aria-selected={i === index}
          onmousedown={(e) => {
            e.preventDefault();
            pick(c.value);
          }}
        >
          <span>{c.label}</span>{#if c.count}<span class="count">{c.count}</span>{/if}
        </li>
      {/each}
    </ul>
  {:else}
    <button class="chip" class:none={!subject} title="Change the subject" onclick={() => ((open = true), (index = 0))}>
      {subject ? `#${subject}` : 'No subject'}
    </button>
  {/if}
</span>

<style>
  .subject {
    position: relative;
    display: inline-block;
  }
  .chip {
    border: 0;
    border-radius: 999px;
    padding: 0.1rem 0.6rem 0.05rem;
    background: color-mix(in srgb, var(--accent) 22%, var(--surface));
    font-size: 0.8125rem;
    font-weight: 600;
    cursor: pointer;
  }
  .chip.none {
    background: transparent;
    box-shadow: inset 0 0 0 1px var(--rule);
    color: var(--muted);
  }
  .chip:hover {
    box-shadow: inset 0 0 0 1px var(--muted);
  }
  input {
    width: 9rem;
    border: 1px solid var(--accent);
    border-radius: 999px;
    background: var(--surface);
    padding: 0.1rem 0.6rem 0.05rem;
    font-size: 0.8125rem;
  }
  input:focus {
    outline: none;
  }
  ul {
    position: absolute;
    z-index: 30;
    top: calc(100% + 0.25rem);
    left: 0;
    min-width: 12rem;
    list-style: none;
    margin: 0;
    padding: 0.25rem;
    background: var(--raised);
    border: 1px solid var(--rule);
    border-radius: var(--radius);
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.18);
  }
  li {
    display: flex;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.3rem 0.5rem 0.2rem;
    border-radius: calc(var(--radius) - 2px);
    font-size: 0.875rem;
    font-weight: 600;
    cursor: pointer;
  }
  li[aria-selected='true'] {
    background: var(--ink);
    color: var(--page);
  }
  .count {
    opacity: 0.7;
    font-weight: 400;
  }
</style>
