<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { ChosenView } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import PluginAccess from "./PluginAccess.svelte";

  let chosen = $state<ChosenView | null>(null);
  const t = $derived(app.t.install);

  const chooseFile = () =>
    app.attempt(async () => {
      chosen = await api.choosePluginFile(app.t.plugins.fileTitle);
    });

  const chooseFolder = () =>
    app.attempt(async () => {
      chosen = await api.choosePluginFolder(app.t.plugins.folderTitle);
    });
</script>

<button class="button quiet" disabled={app.problem !== null} onclick={chooseFolder}>
  {app.t.plugins.addFolder}
</button>
<button class="button" disabled={app.problem !== null} onclick={chooseFile}>
  <Icon name="add" size={16} />{app.t.plugins.addFile}
</button>

{#if chosen}
  {const { details: plugin, reviewed } = $derived(chosen)}
  {const installed = $derived(app.plugin(plugin.id))}
  <Dialog
    title={installed ? t.update(plugin.name) : t.title(plugin.name)}
    confirm={installed ? t.replace : t.confirm}
    onconfirm={() => app.install(plugin)}
    onclose={() => (chosen = null)}
  >
    <p class="soft">
      {app.t.plugins.by(plugin.author)} · {plugin.version} · {plugin.license}
    </p>
    {#if plugin.description}<p>{plugin.description}</p>{/if}
    {#if installed}<p>{t.updateText(installed.details.version, plugin.version)}</p>{/if}
    <PluginAccess {plugin} />
    {#if reviewed}
      <p class="soft">{t.reviewed}</p>
    {:else}
      <p class="warning"><Icon name="warning" size={18} /><span>{t.warning}</span></p>
    {/if}
  </Dialog>
{/if}

<style>
  .warning {
    display: flex;
    gap: 10px;
    padding: 12px 14px;
    border-radius: 8px;
    background: var(--warn-ground);
  }

  .warning :global(svg) {
    margin-top: 2px;
  }
</style>
