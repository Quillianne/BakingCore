<script lang="ts">
  import Empty from "../components/Empty.svelte";
  import InstallOffer from "../components/InstallOffer.svelte";
  import InstallPlugin from "../components/InstallPlugin.svelte";
  import PluginStatus from "../components/PluginStatus.svelte";
  import PluginSwitch from "../components/PluginSwitch.svelte";
  import PluginTabs from "../components/PluginTabs.svelte";
  import PluginTrouble from "../components/PluginTrouble.svelte";
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";

  const t = $derived(app.t.plugins);
</script>

<PluginTabs>
  <button class="button quiet" onclick={() => app.attempt(() => api.openPage("writePlugins"))}>
    {t.write}
  </button>
  <InstallPlugin />
</PluginTabs>

{#each app.plugins as plugin (plugin.details.id)}
  {const { id, name, author, description } = $derived(plugin.details)}
  <article class="card">
    <div class="top">
      <button class="open" onclick={() => app.open({ name: "plugin", plugin: id })}>
        <strong>{name}</strong>
        <span class="soft">{t.by(author)}</span>
      </button>
      {#if plugin.update}<InstallOffer plugin={id} text={t.updateTo(plugin.update)} />{/if}
      <PluginStatus status={plugin.status} />
      <PluginSwitch {plugin} />
    </div>
    {#if description}<p class="soft">{description}</p>{/if}
    <PluginTrouble {plugin} />
  </article>
{:else}
  {#if !app.problem}
    <Empty title={t.emptyTitle} text={t.emptyText}>
      {#if app.catalog.open}
        <button class="button main" onclick={() => app.open({ name: "catalog" })}>
          {t.seeCatalog}
        </button>
      {/if}
    </Empty>
  {/if}
{/each}

<style>
  article {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 16px 20px;
  }

  article:hover {
    border-color: var(--soft);
  }

  .top {
    display: flex;
    align-items: center;
    gap: 14px;
  }

  .top :global([role="switch"]),
  .top :global(.button) {
    position: relative;
  }

  .open {
    flex: 1;
    padding: 0;
    border: 0;
    background: none;
    text-align: left;
    cursor: pointer;
  }

  /* The whole card opens the plugin. */
  .open::before {
    position: absolute;
    inset: 0;
    border-radius: var(--radius);
    content: "";
  }

  .open strong {
    margin-right: 6px;
    font: 600 20px/1.2 var(--title);
  }

  article :global(details) {
    position: relative;
  }
</style>
