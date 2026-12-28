<script lang="ts">
  import type { Snippet } from "svelte";
  import { app } from "../lib/app.svelte";

  let { children }: { children: Snippet } = $props();

  const t = $derived(app.t.plugins);
</script>

<header class="stack">
  <div class="row">
    <h1>{t.title}</h1>
    {@render children()}
  </div>
  <div class="tabs">
    {#each [["plugins", t.installed], ["catalog", t.catalog]] as const as [name, text] (name)}
      <button
        aria-current={app.view.name === name ? "page" : undefined}
        onclick={() => app.open({ name })}
      >
        {text}
      </button>
    {/each}
  </div>
</header>

<style>
  h1 {
    flex: 1;
  }

  .tabs {
    display: flex;
    gap: 24px;
    border-bottom: 1px solid var(--line);
  }

  .tabs button {
    margin-bottom: -1px;
    padding: 0 0 8px;
    border: 0;
    border-bottom: 2px solid transparent;
    background: none;
    color: var(--soft);
    font-weight: 500;
    cursor: pointer;
  }

  .tabs button:hover {
    color: var(--text);
  }

  .tabs [aria-current] {
    border-color: var(--accent);
    color: var(--text);
  }
</style>
