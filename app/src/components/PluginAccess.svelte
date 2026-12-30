<script lang="ts">
  import { ACCOUNTS, app } from "../lib/app.svelte";
  import type { PluginDetails } from "../lib/types";

  let { plugin }: { plugin: PluginDetails } = $props();
  /** Said by the app itself, so that no author can leave it out. */
  const readsAccounts = $derived(plugin.uses.some(({ contract }) => contract === ACCOUNTS));
</script>

<div>
  <h3>{app.t.plugins.access}</h3>
  {#if readsAccounts}
    <p><strong>{app.t.accounts.access}</strong> <span class="soft">{app.t.accounts.accessWhy}</span></p>
  {/if}
  {#each plugin.access as { what, why } (what)}
    <p><strong>{what}</strong> <span class="soft">{why}</span></p>
  {:else}
    {#if !readsAccounts}<p class="soft">{app.t.plugins.accessNone}</p>{/if}
  {/each}
</div>

<style>
  h3 {
    margin-bottom: 4px;
    font-size: 16px;
    font-weight: 600;
  }
</style>
