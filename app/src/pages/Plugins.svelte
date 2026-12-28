<script lang="ts">
  import Empty from "../components/Empty.svelte";
  import InstallPlugin from "../components/InstallPlugin.svelte";
  import PluginStatus from "../components/PluginStatus.svelte";
  import PluginSwitch from "../components/PluginSwitch.svelte";
  import PluginTrouble from "../components/PluginTrouble.svelte";
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";

  const t = $derived(app.t.plugins);
</script>

<header class="row">
  <h1>{t.title}</h1>
  <button class="button quiet" onclick={() => app.attempt(() => api.openPage("writePlugins"))}>
    {t.write}
  </button>
  <InstallPlugin />
</header>

{#each app.plugins as plugin (plugin.details.id)}
  {const { id, name, author, description } = $derived(plugin.details)}
  <article class="card">
    <div class="top">
      <button class="open" onclick={() => app.open({ name: "plugin", plugin: id })}>
        <strong>{name}</strong>
        <span class="soft">{t.by(author)}</span>
      </button>
      <PluginStatus status={plugin.status} />
      <PluginSwitch {plugin} />
    </div>
    {#if description}<p class="soft">{description}</p>{/if}
    <PluginTrouble {plugin} />
  </article>
{:else}
  {#if !app.problem}<Empty title={t.emptyTitle} text={t.emptyText} />{/if}
{/each}

<style>
  h1 {
    flex: 1;
  }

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

  .top :global([role="switch"]) {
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
