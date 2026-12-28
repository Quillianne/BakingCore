<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { PluginDetails } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import PluginAccess from "./PluginAccess.svelte";

  let chosen = $state<PluginDetails | null>(null);
  const t = $derived(app.t.install);
  const installed = $derived(chosen && app.plugin(chosen.id));

  const choose = () =>
    app.attempt(async () => {
      chosen = await api.choosePlugin(app.t.plugins.chooseTitle);
    });

  const install = ({ id, name }: PluginDetails) =>
    app.attempt(async () => {
      await api.installChosenPlugin(id);
      app.say(t.done(name));
    });
</script>

<button class="button main" disabled={app.problem !== null} onclick={choose}>
  <Icon name="add" size={16} />{app.t.plugins.add}
</button>

{#if chosen}
  {const plugin = $derived(chosen)}
  <Dialog
    title={installed ? t.update(plugin.name) : t.title(plugin.name)}
    confirm={installed ? t.replace : t.confirm}
    onconfirm={() => install(plugin)}
    onclose={() => (chosen = null)}
  >
    <p class="soft">
      {app.t.plugins.by(plugin.author)} · {plugin.version} · {plugin.license}
    </p>
    {#if plugin.description}<p>{plugin.description}</p>{/if}
    {#if installed}<p>{t.updateText(installed.details.version, plugin.version)}</p>{/if}
    <PluginAccess {plugin} />
    <p class="warning"><Icon name="warning" size={18} /><span>{t.warning}</span></p>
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
