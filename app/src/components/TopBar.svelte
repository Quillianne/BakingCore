<script lang="ts">
  import { app, LOCAL, type View } from "../lib/app.svelte";
  import Icon from "./Icon.svelte";
  import Logo from "./Logo.svelte";
  import MiniScore from "./MiniScore.svelte";
  import PcBadge from "./PcBadge.svelte";
  import Tools from "./Tools.svelte";

  const t = $derived(app.t);
  const hasUpdate = $derived(!["unsupported", "none"].includes(app.update.type));
  const game = $derived(
    app.simulation && app.main === LOCAL
      ? "simulated"
      : app.stateOf(app.main).connection === "connected"
        ? "connected"
        : "searching",
  );
  const match = $derived(app.stateOf(app.main).match);

  const tools = $derived(
    app.tools.map(({ plugin, page }) => {
      const view: View = { name: "panel", plugin: plugin.details.id, page: page.name };
      return {
        key: `${view.plugin}/${view.page}`,
        text: app.inLanguage(page.title),
        current: isCurrent(view),
        open: () => app.open(view),
      };
    }),
  );

  function isCurrent(view: View): boolean {
    const current = app.view;
    if (view.name === "panel") {
      return (
        current.name === "panel" && current.plugin === view.plugin && current.page === view.page
      );
    }
    if (current.name === "panel") return view.name === "overlays" && app.inEditor;
    const isPlugins = ["plugin", "catalog", "offer"].includes(current.name);
    return current.name === view.name || (isPlugins && view.name === "plugins");
  }
</script>

<nav class="top">
  <div class="brand"><Logo /><span>BakingCore</span></div>
  {#each ["match", "overlays", "pcs"] as const as name (name)}
    <button
      class="link big"
      aria-current={isCurrent({ name }) ? "page" : undefined}
      onclick={() => app.open({ name })}
    >
      {t.nav[name]}
    </button>
  {/each}
  <Tools {tools} label={t.nav.panels} />

  <div class="game">
    {#if app.hasOtherPcs}
      <span class="main-game" title={t.game.main}><PcBadge source={app.main} /></span>
    {/if}
    {#if match && !isCurrent({ name: "match" })}
      <button class="score" aria-label={t.nav.match} onclick={() => app.watch(app.main)}>
        <MiniScore {match} />
      </button>
    {:else}
      <span class={["state", game]} title={t.game[game]}><span>{t.game[game]}</span></span>
    {/if}
  </div>
  {#if hasUpdate}
    <button
      class="link update"
      title={t.update.ready}
      onclick={() => app.open({ name: "settings" })}
    >
      <Icon name="update" /><span class="unseen">{t.update.ready}</span>
    </button>
  {/if}
  {#each ["plugins", "journal", "settings"] as const as name (name)}
    <button
      class="link"
      title={t.nav[name]}
      aria-current={isCurrent({ name }) ? "page" : undefined}
      onclick={() => app.open({ name })}
    >
      <Icon {name} /><span class="unseen">{t.nav[name]}</span>
    </button>
  {/each}
</nav>

<style>
  .update {
    color: var(--accent-text);
  }

  .link {
    position: relative;
  }

  .game {
    display: flex;
    flex: none;
    align-items: center;
    gap: 12px;
    padding: 0 10px;
    font-size: 13px;
  }

  .score {
    width: 124px;
    padding: 0;
    border: 0;
    background: none;
    cursor: pointer;
  }

  .state {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--soft);
  }

  .state::before {
    width: 8px;
    height: 8px;
    background: var(--off);
    content: "";
  }

  .connected::before {
    background: var(--good);
  }

  .simulated::before {
    background: var(--accent);
  }

  @media (max-width: 1000px) {
    .main-game,
    .state span {
      display: none;
    }
  }

  @media (max-width: 820px) {
    .brand {
      padding: 0 11px;
    }

    .brand span {
      display: none;
    }
  }
</style>
