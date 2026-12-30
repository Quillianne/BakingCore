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

<div>
  {#each app.plugins as plugin (plugin.details.id)}
    {const { id, name, author, description } = $derived(plugin.details)}
    <article>
      <button class="open" onclick={() => app.open({ name: "plugin", plugin: id })}>
        <h2>{name}</h2>
        <span class="soft">{t.by(author)}</span>
      </button>
      <p>{description}</p>
      {#if plugin.update}<InstallOffer plugin={id} text={t.updateTo(plugin.update)} main />{/if}
      <PluginStatus status={plugin.status} />
      <PluginSwitch {plugin} />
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
</div>

<style>
  article {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 14px;
    min-height: 46px;
    padding: 6px 0;
    border-top: 1px solid var(--line);
  }

  article:hover h2 {
    text-decoration: underline;
    text-underline-offset: 3px;
  }

  article :global([role="switch"]),
  article :global(.button),
  article :global(details) {
    position: relative;
  }

  p {
    flex: 1;
    min-width: 200px;
  }

  .open {
    width: 150px;
    padding: 0;
    border: 0;
    background: none;
    text-align: left;
    cursor: pointer;
  }

  h2 {
    font: inherit;
    font-weight: 600;
    text-transform: none;
  }

  .open span {
    font-size: 12.5px;
  }

  /* The whole line opens the plugin. */
  .open::before {
    position: absolute;
    inset: 0;
    content: "";
  }
</style>
