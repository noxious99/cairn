<script lang="ts" module>
  // Line icons on a 24-unit grid, drawn in the current text colour.
  const paths = {
    trash: 'M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3',
    check: 'M20 6 9 17l-5-5',
    archive: 'M3 4h18v4H3zM5 8v11a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1V8M10 12h4',
    keep: 'M6 3h12v18l-6-4-6 4z',
    inbox: 'M3 13h5l1.5 3h5l1.5-3h5M5 5h14l2 8v6a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-6z',
    back: 'M19 12H5M11 18l-6-6 6-6',
    close: 'M6 6l12 12M18 6 6 18',
    expand: 'M14 4h6v6M10 20H4v-6M20 4l-7 7M4 20l7-7',
    pencil: 'M15.5 4.5l4 4L8 20H4v-4zM13 7l4 4',
    restore: 'M4 5v5h5M4.6 15a8 8 0 1 0 1.9-8.3L4 10',
    keyboard: 'M3 6h18v12H3zM7 10h.01M11 10h.01M15 10h.01M8 14h8',
    fit: 'M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5',
    plus: 'M12 5v14M5 12h14',
    minus: 'M5 12h14',
  } as const;
  export type IconName = keyof typeof paths;
</script>

<script lang="ts">
  let { name, size = '1.125rem' }: { name: IconName; size?: string } = $props();
</script>

<svg
  class="icon"
  viewBox="0 0 24 24"
  width={size}
  height={size}
  fill="none"
  stroke="currentColor"
  stroke-width="1.75"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  <path d={paths[name]} />
</svg>

<style>
  .icon {
    flex: none;
    display: block;
  }
</style>
