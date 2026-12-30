<script lang="ts">
  const paths = {
    match: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Zm0 5 4 3-1.5 4.5h-5L8 11l4-3Z",
    plugins: "M9 3v5M15 3v5M6 8h12v4a6 6 0 0 1-12 0V8Zm6 10v3",
    overlays: "M3 5h18v12H3V5Zm5 16h8M6 14h5",
    pcs: "M3 5h11v8H3V5Zm5.5 8v4M5 17h7M17 9h4v10h-6v-3",
    journal: "M6 3h12v18H6V3Zm3 5h6M9 12h6M9 16h3",
    settings: "M4 7h9M17 7h3M4 17h3M11 17h9M15 4.5v5M9 14.5v5",
    update: "M12 4v11m-5-5 5 5 5-5M5 20h14",
    back: "m14 6-6 6 6 6",
    up: "m6 14 6-6 6 6",
    down: "m6 10 6 6 6-6",
    add: "M12 5v14M5 12h14",
    copy: "M9 9h11v11H9V9Zm-4 6H4V4h11v1",
    renew: "M19 12a7 7 0 1 1-2-5l2 2M19 4v5h-5",
    remove: "M5 7h14M9 7V4h6v3M7 7l1 13h8l1-13",
    warning: "M12 4 2.5 20h19L12 4Zm0 6v5M12 17.4v.1",
    close: "m6 6 12 12M18 6 6 18",
    play: "M7 4.5v15l12-7.5-12-7.5Z",
    stop: "M6 6h12v12H6V6Z",
  };

  let { name, size = 16 }: { name: keyof typeof paths; size?: number } = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="2"
  stroke-linecap="square"
  aria-hidden="true"
>
  <path d={paths[name]} />
</svg>

<style>
  svg {
    flex: none;
  }
</style>
