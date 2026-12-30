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

<section class={{ golden }}>
  <div>
    <h2 class="title">{title}</h2>
    <p>{text}</p>
  </div>
  {#if children}<div class="row">{@render children()}</div>{/if}
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 14px;
    padding: 16px;
    background: var(--surface);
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

  h2 {
    margin-bottom: 4px;
  }
</style>
