<script lang="ts">
  import Dialog from "../components/Dialog.svelte";
  import Icon from "../components/Icon.svelte";
  import InstallOffer from "../components/InstallOffer.svelte";
  import PluginAccess from "../components/PluginAccess.svelte";
  import PluginShortcuts from "../components/PluginShortcuts.svelte";
  import PluginStatus from "../components/PluginStatus.svelte";
  import PluginSwitch from "../components/PluginSwitch.svelte";
  import PluginTrouble from "../components/PluginTrouble.svelte";
  import SceneCard from "../components/SceneCard.svelte";
  import { api } from "../lib/api";
  import { ACCOUNTS, app, isActive, scenesOf } from "../lib/app.svelte";
  import type { PluginView } from "../lib/types";

  let { plugin }: { plugin: PluginView } = $props();

  let uninstalling = $state(false);
  const t = $derived(app.t.plugins);
  const details = $derived(plugin.details);
  const id = $derived(details.id);
  /** The accounts come from the app itself, and are told with what the plugin accesses. */
  const needs = $derived(details.uses.filter(({ contract }) => contract !== ACCOUNTS));
  const panels = $derived(details.pages.filter((page) => page.kind === "panel"));
  const scenes = $derived(scenesOf(plugin));

  const reload = () =>
    app.attempt(async () => {
      await api.reloadPlugin(id);
      app.say(t.reloaded);
    });

  const uninstall = () => {
    const { name } = details;
    return app.attempt(async () => {
      await api.uninstallPlugin(id);
      app.say(t.uninstalled(name));
      app.open({ name: "plugins" });
    });
  };
</script>

<button class="button quiet back" onclick={() => app.open({ name: "plugins" })}>
  <Icon name="back" size={16} />{t.back}
</button>

<header class="head">
  <h1>{details.name}</h1>
  {#if plugin.update}<InstallOffer plugin={id} text={t.updateTo(plugin.update)} main />{/if}
  <PluginStatus status={plugin.status} />
  <PluginSwitch {plugin} />
</header>
{#if details.description}<p>{details.description}</p>{/if}

<PluginTrouble {plugin} />
{#if plugin.status.type === "failed"}
  <div>
    <button
      class="button main"
      onclick={() => app.attempt(() => api.setPluginEnabled(id, true))}
    >
      {t.retry}
    </button>
  </div>
{/if}

{#if isActive(plugin) && panels.length > 0}
  <section class="card stack">
    <h2>{t.panels}</h2>
    {#each panels as page (page.name)}
      <div class="panel">
        <strong>{app.inLanguage(page.title)}</strong>
        <button
          class="button"
          onclick={() => app.open({ name: "panel", plugin: id, page: page.name })}
        >
          {t.open}
        </button>
      </div>
    {/each}
  </section>
{/if}

{#if isActive(plugin) && scenes.length > 0}
  <section class="card stack">
    <h2>{t.scenes}</h2>
    <div class="scenes">
      {#each scenes as scene (scene.key)}<SceneCard {scene} />{/each}
    </div>
  </section>
{/if}

{#if isActive(plugin) && plugin.shortcuts.length > 0}<PluginShortcuts {plugin} />{/if}

<section class="card stack">
  <h2>{t.about}</h2>
  <dl class="selectable">
    <dt>{t.version}</dt>
    <dd>{details.version}</dd>
    <dt>{t.author}</dt>
    <dd>{details.author}</dd>
    <dt>{t.license}</dt>
    <dd>{details.license}</dd>
    <dt>{t.review}</dt>
    <dd>{plugin.reviewed ? t.reviewed : t.notReviewed}</dd>
    <dt>{t.id}</dt>
    <dd>{id}</dd>
    {#if needs.length > 0}
      <dt>{t.needs}</dt>
      <dd>
        {#each needs as used (used.contract)}
          <div>
            {used.contract}
            {used.version}
            {#if used.optional}<span class="soft">({t.optional})</span>{/if}
          </div>
        {/each}
      </dd>
    {/if}
  </dl>
  <PluginAccess plugin={details} />
  <div class="row">
    <button class="button" onclick={() => app.attempt(() => api.openPluginFolder(id))}>
      {t.folder}
    </button>
    <button class="button" onclick={reload}>{t.reload}</button>
    <button class="button danger" onclick={() => (uninstalling = true)}>{t.uninstall}</button>
  </div>
</section>

{#if uninstalling}
  <Dialog
    title={t.uninstallTitle(details.name)}
    confirm={t.uninstall}
    danger
    onconfirm={uninstall}
    onclose={() => (uninstalling = false)}
  >
    <p>{t.uninstallText}</p>
  </Dialog>
{/if}

<style>
  .button.back {
    align-self: flex-start;
    margin-left: calc(var(--side-gap) - 16px);
  }

  .head {
    gap: 14px;
  }

  .scenes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(330px, 1fr));
    gap: 32px 24px;
  }

  .panel {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  strong {
    font-weight: 600;
  }

  dl {
    display: grid;
    grid-template-columns: minmax(110px, auto) 1fr;
    gap: 6px 20px;
    margin: 0;
  }

  dt {
    color: var(--soft);
  }

  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
</style>
