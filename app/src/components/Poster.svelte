<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    text: string;
    /** In the colour of the app, for what the user has to do. */
    golden?: boolean;
    children?: Snippet;
  }
  let { title, text, golden = false, children }: Props = $props();
</script>

<section class={["band", { golden }]}>
  <div class="text">
    <h2>{title}</h2>
    <p>{text}</p>
  </div>
  {#if children}<div class="row">{@render children()}</div>{/if}
</section>

<style>
  section {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 20px;
    padding: 16px var(--side-gap);
  }

  .golden {
    --button: var(--ink);
    --button-hover: #3a322b;
    background: var(--accent);
    color: var(--ink);
  }

  .golden :global(.button) {
    color: var(--paper);
  }

  .text {
    flex: 1;
    min-width: 260px;
  }

  h2 {
    font-size: 22px;
    line-height: 1.3;
  }

  p {
    max-width: 90ch;
  }
</style>
