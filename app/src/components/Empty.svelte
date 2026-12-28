<script lang="ts">
  import type { Snippet } from "svelte";

  let { title, text, children }: { title: string; text: string; children?: Snippet } = $props();
</script>

<div class="card">
  <h2>{title}</h2>
  <p class="soft">{text}</p>
  {#if children}<div class="row">{@render children()}</div>{/if}
</div>

<style>
  p {
    max-width: 60ch;
    margin-top: 6px;
  }

  .row {
    margin-top: 16px;
  }
</style>
