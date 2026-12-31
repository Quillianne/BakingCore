<script lang="ts">
  import Accounts from "../components/Accounts.svelte";
  import AppUpdate from "../components/AppUpdate.svelte";
  import Choice from "../components/Choice.svelte";
  import Columns from "../components/Columns.svelte";
  import GameFolders from "../components/GameFolders.svelte";
  import PluginSettings from "../components/PluginSettings.svelte";
  import ShortcutField from "../components/ShortcutField.svelte";
  import Switch from "../components/Switch.svelte";
  import ToolOrder from "../components/ToolOrder.svelte";
  import { api } from "../lib/api";
  import { app, toolKey } from "../lib/app.svelte";

  let { part }: { part?: string } = $props();

  const t = $derived(app.t.settings);
  const parts = $derived(
    (["general", "game", "accounts", "tools", "about"] as const).filter(
      // With one tool, there is nothing to order.
      (name) => name !== "tools" || app.tools.length > 1,
    ),
  );
  const plugin = $derived(app.pluginSettings.find((one) => toolKey(one) === part));
  /** The plugin that was asked for may be off. */
  const current = $derived(plugin ? undefined : (parts.find((name) => name === part) ?? "general"));

  async function enable(folder: string) {
    if (await app.changeGame(() => api.enableGameApi(folder))) app.say(app.t.setup.enabled);
  }

  async function restore(folder: string) {
    if (await app.changeGame(() => api.restoreGameFile(folder))) app.say(t.restored);
  }
</script>

{#snippet item(key: string, title: string, text: string, chosen: boolean)}
  <button class="item" aria-current={chosen ? "true" : undefined} onclick={() => app.turnTo(key)}>
    <strong>{title}</strong>
    <span class="soft">{text}</span>
  </button>
{/snippet}

<Columns list full={plugin !== undefined}>
  {#snippet column()}
    <h1 class="unseen">{t.title}</h1>
    {#each parts as name (name)}
      {@render item(name, t.parts[name], t.hints[name], name === current)}
    {/each}
    {#if app.pluginSettings.length > 0}
      <h2 class="plugins soft">{t.plugins}</h2>
      {#each app.pluginSettings as one (toolKey(one))}
        {@render item(
          toolKey(one),
          app.inLanguage(one.page.title),
          t.fromPlugin(one.plugin.details.name),
          one === plugin,
        )}
      {/each}
    {/if}
  {/snippet}

  {#if plugin}
    {#key toolKey(plugin)}
      <PluginSettings plugin={plugin.plugin.details.id} page={plugin.page} />
    {/key}
  {:else if current}
    <header class="head"><h2 class="title">{t.parts[current]}</h2></header>
  {/if}
  {#if current === "general"}
    <section class="card part">
      <h2>{t.appearance}</h2>
      <div class="line">
        {t.theme}
        <Choice
          label={t.theme}
          value={app.settings.theme}
          choices={[
            ["system", t.system],
            ["dark", t.dark],
            ["light", t.light],
          ]}
          onchange={(theme) => app.change({ theme })}
        />
      </div>
      <div class="line">
        {t.language}
        <Choice
          label={t.language}
          value={app.settings.language}
          choices={[
            ["system", t.system],
            ["english", "English"],
            ["french", "Français"],
          ]}
          onchange={(language) => app.change({ language })}
        />
      </div>
    </section>

    <section class="card part">
      <h2>{t.behaviour}</h2>
      <div class="line">
        <div>
          {t.keepRunning}
          <p class="soft">{app.system === "macos" ? t.keepRunningMac : t.keepRunningText}</p>
        </div>
        <Switch
          checked={app.settings.keepRunning}
          label={t.keepRunning}
          onchange={(keepRunning) => app.change({ keepRunning })}
        />
      </div>
    </section>

    <section class="card part">
      <h2>{app.t.shortcuts.title}</h2>
      <div class="line">
        <div>
          {app.t.inGame.shortcut}
          <p class="soft">
            {app.inGame.shortcut ? app.t.inGame.menuText : app.t.inGame.shortcutTaken}
          </p>
        </div>
        <ShortcutField
          value={app.settings.inGame.shortcut}
          label={app.t.inGame.shortcut}
          onchange={(shortcut) => app.setInGameShortcut(shortcut)}
        />
      </div>
    </section>
  {:else if current === "game"}
    <section class="card part">
      <h2>{t.game}</h2>
      {#each app.installations ?? [] as game (game.folder)}
        <div class="line">
          <div>
            {#if game.problem}
              {app.t.problems[game.problem.code]}
            {:else if game.enabled}
              {t.on} <span class="soft">({t.rate(game.packetRate)})</span>
            {:else}
              {t.off}
            {/if}
            <p class="soft selectable path">{game.folder}</p>
          </div>
          {#if !game.problem && !game.enabled}
            <button class="button main" onclick={() => enable(game.folder)}>
              {app.t.setup.enable}
            </button>
          {:else if game.hasBackup}
            <button class="button" onclick={() => restore(game.folder)}>{t.restore}</button>
          {/if}
        </div>
      {:else}
        {#if app.system === "macos"}
          <p class="soft">{app.t.setup.macTitle}</p>
        {:else}
          <p>{app.t.setup.missingTitle}. {app.t.setup.missingText}</p>
          <GameFolders />
        {/if}
      {/each}
      <div>
        <button
          class="button"
          onclick={() => app.changeGame(() => api.chooseGameFolder(app.t.setup.chooseTitle))}
        >
          {app.installations?.length ? t.other : app.t.setup.choose}
        </button>
      </div>
    </section>
  {:else if current === "accounts"}
    <Accounts />
  {:else if current === "tools"}
    <ToolOrder />
  {:else if current === "about"}
    <section class="card part">
      <h2>{t.about}</h2>
      <p>BakingCore · {t.version(app.version)}<br /><span class="soft">{t.licence}</span></p>
      <AppUpdate />
      <div class="row">
        <button class="button" onclick={() => app.attempt(() => api.openPage("home"))}>
          {t.source}
        </button>
        <button class="button" onclick={() => app.attempt(() => api.openPage("issues"))}>
          {t.report}
        </button>
      </div>
    </section>
  {/if}
</Columns>

<style>
  .plugins {
    margin-top: 10px;
    padding: 12px 16px 4px;
    border-top: 1px solid var(--line);
    font-size: 12.5px;
    font-weight: 400;
  }

  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 20px;
  }

  .line > div:first-child:not(:only-child) {
    flex: 1;
    min-width: 240px;
  }

  .line p {
    font-size: 13px;
  }

  .path {
    overflow-wrap: anywhere;
  }
</style>
