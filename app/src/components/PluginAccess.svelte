<script lang="ts">
  import { app } from "../lib/app.svelte";
  import type { PluginDetails } from "../lib/types";

  let { plugin }: { plugin: PluginDetails } = $props();
</script>

<div>
  <h3>{app.t.plugins.access}</h3>
  {#each plugin.access as { what, why } (what)}
    <p><strong>{what}</strong> <span class="soft">{why}</span></p>
  {:else}
    <p class="soft">{app.t.plugins.accessNone}</p>
  {/each}
</div>

<style>
  h3 {
    margin-bottom: 4px;
    font-size: 15px;
    font-weight: 600;
  }
</style>
