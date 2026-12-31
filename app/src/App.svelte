<script lang="ts">
  import AccountProposal from "./components/AccountProposal.svelte";
  import BackBar from "./components/BackBar.svelte";
  import Notice from "./components/Notice.svelte";
  import PluginProposal from "./components/PluginProposal.svelte";
  import TopBar from "./components/TopBar.svelte";
  import { api } from "./lib/api";
  import { app } from "./lib/app.svelte";
  import Catalog from "./pages/Catalog.svelte";
  import Journal from "./pages/Journal.svelte";
  import Match from "./pages/Match.svelte";
  import Offer from "./pages/Offer.svelte";
  import Overlays from "./pages/Overlays.svelte";
  import Panels from "./pages/Panels.svelte";
  import Pcs from "./pages/Pcs.svelte";
  import Plugin from "./pages/Plugin.svelte";
  import Plugins from "./pages/Plugins.svelte";
  import Settings from "./pages/Settings.svelte";

  const systemLight = matchMedia("(prefers-color-scheme: light)");
  let isSystemLight = $state(systemLight.matches);
  systemLight.onchange = () => (isSystemLight = systemLight.matches);

  const theme = $derived(
    app.settings.theme === "system" ? (isSystemLight ? "light" : "dark") : app.settings.theme,
  );
  const plugin = $derived(app.view.name === "plugin" ? app.plugin(app.view.plugin) : undefined);
  const offer = $derived(app.view.name === "offer" ? app.offer(app.view.plugin) : undefined);

  void app.attempt(() => app.start());

  $effect(() => {
    document.documentElement.dataset.theme = theme;
    document.documentElement.lang = app.locale;
  });
  $effect(() => {
    const { show, quit } = app.t.tray;
    if (app.ready) void api.labelTray(app.locale, show, quit);
  });
</script>

<div class="layout">
  <TopBar />
  <main>
    {#if app.ready}
      {#if app.previous}<BackBar />{/if}
      <Panels />
      {#if app.view.name !== "panel"}
        <!-- The settings change their parts by themselves. -->
        {#key app.view.name === "settings" ? "settings" : app.view}
          <div class="scroll">
            <div class="page stack">
              {#if app.problem}
                <section class="card problem">
                  <h2>{app.t.startProblem.title}</h2>
                  <p>{app.t.problems[app.problem.code]}</p>
                  <p class="soft selectable">{app.problem.detail}</p>
                  <button class="button" onclick={() => app.attempt(() => app.startAgain())}>
                    {app.t.startProblem.again}
                  </button>
                </section>
              {/if}
              {#if app.view.name === "match"}
                <Match />
              {:else if plugin}
                <Plugin {plugin} />
              {:else if app.view.name === "plugins" || app.view.name === "plugin"}
                <Plugins />
              {:else if offer}
                <Offer {offer} />
              {:else if app.view.name === "catalog" || app.view.name === "offer"}
                <Catalog />
              {:else if app.view.name === "overlays"}
                <Overlays />
              {:else if app.view.name === "pcs"}
                <Pcs />
              {:else if app.view.name === "journal"}
                <Journal />
              {:else if app.view.name === "settings"}
                <Settings part={app.view.part} />
              {/if}
            </div>
          </div>
        {/key}
      {/if}
    {/if}
  </main>
</div>
{#if app.ready}
  <PluginProposal />
  <AccountProposal />
{/if}
{#if !app.inDialog}<Notice />{/if}

<style>
  .layout {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    grid-template-columns: minmax(0, 1fr);
    height: 100%;
  }

  main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }

  .page {
    --gap: 14px;
    min-height: 100%;
    padding: 9px 0 24px;
  }

  .page > :global(:where(:not(dialog))) {
    margin-inline: var(--side-gap);
  }

  /* Its two columns scroll on their own. */
  .page:has(> :global(.columns)) {
    height: 100%;
    padding: 0;
  }

  .page > :global(:is(.band, .columns)) {
    margin-inline: 0;
  }

  .problem .button {
    margin-top: 10px;
  }

  .problem h2 {
    color: var(--bad);
  }
</style>
