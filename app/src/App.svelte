<script lang="ts">
  import AccountProposal from "./components/AccountProposal.svelte";
  import Notice from "./components/Notice.svelte";
  import PluginProposal from "./components/PluginProposal.svelte";
  import Sidebar from "./components/Sidebar.svelte";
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
  <Sidebar />
  <main>
    {#if app.ready}
      <Panels />
      {#if app.view.name !== "panel"}
        {#key app.view}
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
              {:else}
                <Settings />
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
    grid-template-columns: auto 1fr;
    height: 100%;
  }

  main {
    min-width: 0;
    min-height: 0;
  }

  .scroll {
    height: 100%;
    overflow-y: auto;
  }

  .page {
    --gap: 20px;
    min-height: 100%;
    padding: 14px 0 32px;
  }

  .page > :global(:where(:not(dialog))) {
    margin-inline: var(--side-gap);
  }

  /* A page whose title is only read aloud starts with a field of colour. */
  .page:has(> :global(.unseen:first-child)) {
    padding-top: 0;
  }

  .page > :global(.band) {
    margin-inline: 0;
  }

  .problem .button {
    margin-top: 12px;
  }

  .problem h2 {
    color: var(--bad);
  }
</style>
