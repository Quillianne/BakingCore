<script lang="ts">
  import type { Snippet } from "svelte";
  import { app } from "../lib/app.svelte";

  let { children }: { children: Snippet } = $props();

  const t = $derived(app.t.plugins);
</script>

<header class="stack">
  <div class="head">
    <h1>{t.title}</h1>
    {@render children()}
  </div>
  <div class="tabs">
    {#each [["plugins", t.installed], ["catalog", t.catalog]] as const as [name, text] (name)}
      <button
        class="tab"
        aria-current={app.view.name === name ? "page" : undefined}
        onclick={() => app.open({ name })}
      >
        {text}
      </button>
    {/each}
  </div>
</header>

<style>
  .stack {
    gap: 8px;
  }

  .tabs {
    display: flex;
  }
</style>
