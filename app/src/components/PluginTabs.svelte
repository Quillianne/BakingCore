<script lang="ts">
  import type { Snippet } from "svelte";
  import { app } from "../lib/app.svelte";

  let { children }: { children: Snippet } = $props();

  const t = $derived(app.t.plugins);
</script>

<header class="head">
  <h1>{t.title}</h1>
  <div class="tabs">
    {#each [["plugins", t.installed], ["catalog", t.catalog]] as const as [name, text] (name)}
      {const current = $derived(app.view.name === name)}
      <button
        class={["button", { chosen: current }]}
        aria-current={current ? "page" : undefined}
        onclick={() => app.open({ name })}
      >
        {text}
      </button>
    {/each}
  </div>
  {@render children()}
</header>

<style>
  .tabs {
    display: flex;
  }
</style>
