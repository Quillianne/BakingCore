<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    /** What stays in sight at the left. */
    column: Snippet;
    /** The column is a list, in which something is chosen. */
    list?: boolean;
    /** The rest is a page of its own, up to the edges. */
    full?: boolean;
    children: Snippet;
  }
  let { column, list = false, full = false, children }: Props = $props();
</script>

<div class="columns">
  <aside class={{ list }}>{@render column()}</aside>
  <div class={["body stack", { full }]}>{@render children()}</div>
</div>

<style>
  .columns {
    display: grid;
    flex: 1;
    grid-template-columns: 220px minmax(0, 1fr);
    min-height: 0;
    margin: 0;
  }

  aside,
  .body {
    position: relative;
    min-height: 0;
    overflow-y: auto;
  }

  aside {
    background: var(--side);
  }

  .list {
    --button: var(--ground);
    padding: 8px 0;
    background: var(--surface);
  }

  .body {
    --gap: 14px;
    padding: 9px var(--side-gap) 24px;
  }

  .full {
    padding: 0;
  }

  .body > :global(.band) {
    margin-inline: calc(-1 * var(--side-gap));
  }

  @media (max-width: 820px) {
    .columns {
      grid-template-columns: 190px minmax(0, 1fr);
    }
  }
</style>
