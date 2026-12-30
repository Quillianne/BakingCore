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

<section class={["band", { golden, long: title.length > 24 }]}>
  <h2>{title}</h2>
  <p>{text}</p>
  {#if children}<div class="row">{@render children()}</div>{/if}
</section>

<style>
  section {
    display: flex;
    flex: 1;
    flex-direction: column;
    justify-content: flex-end;
    min-height: 340px;
    padding: 32px var(--side-gap);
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
    font-size: clamp(56px, 12vw, 160px);
    line-height: 1.05;
    overflow-wrap: normal;
  }

  .long h2 {
    font-size: clamp(44px, 6vw, 84px);
  }

  p {
    max-width: 62ch;
    margin-top: 14px;
    font-size: 18px;
    font-weight: 500;
  }

  .row {
    margin-top: 20px;
  }
</style>
