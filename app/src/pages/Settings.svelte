<script lang="ts">
  import Accounts from "../components/Accounts.svelte";
  import AppUpdate from "../components/AppUpdate.svelte";
  import Choice from "../components/Choice.svelte";
  import Columns from "../components/Columns.svelte";
  import Switch from "../components/Switch.svelte";
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";

  const t = $derived(app.t.settings);
  const parts = $derived([
    ["appearance", t.appearance],
    ["behaviour", t.behaviour],
    ["game", t.game],
    ["accounts", app.t.accounts.title],
    ["about", t.about],
  ] as const);
  let chosen = $state("appearance");

  function show(part: string) {
    chosen = part;
    document.getElementById(part)?.scrollIntoView({ block: "start" });
  }

  async function enable(folder: string) {
    if (await app.changeGame(() => api.enableGameApi(folder))) app.say(app.t.setup.enabled);
  }

  async function restore(folder: string) {
    if (await app.changeGame(() => api.restoreGameFile(folder))) app.say(t.restored);
  }
</script>

<Columns list>
  {#snippet column()}
    {#each parts as [part, title] (part)}
      <button class="item" aria-current={part === chosen ? "true" : undefined} onclick={() => show(part)}>
        <strong>{title}</strong>
      </button>
    {/each}
  {/snippet}

  <header class="head"><h1>{t.title}</h1></header>

  <section class="card part" id="appearance">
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

  <section class="card part" id="behaviour">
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

  <section class="card part" id="game">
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

  <section class="card part" id="about">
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
</Columns>

<style>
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
