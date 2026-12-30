<script lang="ts">
  import Accounts from "../components/Accounts.svelte";
  import AppUpdate from "../components/AppUpdate.svelte";
  import Switch from "../components/Switch.svelte";
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { Language, Theme } from "../lib/types";

  const t = $derived(app.t.settings);

  async function enable(folder: string) {
    if (await app.changeGame(() => api.enableGameApi(folder))) app.say(app.t.setup.enabled);
  }

  async function restore(folder: string) {
    if (await app.changeGame(() => api.restoreGameFile(folder))) app.say(t.restored);
  }
</script>

<h1>{t.title}</h1>

<section class="card stack">
  <h2>{t.appearance}</h2>
  <label class="line">
    {t.language}
    <select
      value={app.settings.language}
      onchange={(event) => app.change({ language: event.currentTarget.value as Language })}
    >
      <option value="system">{t.system}</option>
      <option value="english">English</option>
      <option value="french">Français</option>
    </select>
  </label>
  <label class="line">
    {t.theme}
    <select
      value={app.settings.theme}
      onchange={(event) => app.change({ theme: event.currentTarget.value as Theme })}
    >
      <option value="system">{t.system}</option>
      <option value="dark">{t.dark}</option>
      <option value="light">{t.light}</option>
    </select>
  </label>
</section>

<section class="card stack">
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

<section class="card stack">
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
    <p class="soft">
      {app.system === "macos" ? app.t.setup.macTitle : app.t.setup.missingTitle}
    </p>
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

<Accounts />

<section class="card stack">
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

<style>
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
  }

  .line p {
    font-size: 14px;
  }

  .path {
    overflow-wrap: anywhere;
  }
</style>
