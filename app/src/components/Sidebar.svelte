<script lang="ts">
  import { app, LOCAL, type View } from "../lib/app.svelte";
  import Icon from "./Icon.svelte";
  import Logo from "./Logo.svelte";
  import MiniScore from "./MiniScore.svelte";
  import PcBadge from "./PcBadge.svelte";

  type Simple = "match" | "plugins" | "overlays" | "pcs" | "journal" | "settings";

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

{#snippet link(view: View, icon: Simple | null, text: string, big = false)}
  <button
    class={["link", { big }]}
    aria-current={isCurrent(view) ? "page" : undefined}
    onclick={() => app.open(view)}
  >
    {#if icon}<Icon name={icon} />{:else}<i class="initial" aria-hidden="true">{text[0]}</i>{/if}
    <span>{text}</span>
  </button>
{/snippet}

<nav class="side">
  <div class="brand"><Logo />BakingCore</div>

  <div class="first">
    {#each ["match", "overlays", "pcs"] as const as name (name)}
      {@render link({ name }, name, t.nav[name], true)}
    {/each}
  </div>

  <div class="tools">
    {#if app.tools.length > 0}
      <p class="soft">{t.nav.panels}</p>
      {#each app.tools as { plugin, page } (`${plugin.details.id}/${page.name}`)}
        {@render link(
          { name: "panel", plugin: plugin.details.id, page: page.name },
          null,
          app.inLanguage(page.title),
        )}
      {/each}
    {/if}
  </div>

  {#if hasUpdate}
    <button class="link update" onclick={() => app.open({ name: "settings" })}>
      <Icon name="update" /><span>{t.update.ready}</span>
    </button>
  {/if}
  {#each ["plugins", "journal", "settings"] as const as name (name)}
    {@render link({ name }, name, t.nav[name])}
  {/each}

  <div class="foot">
    {#if app.hasOtherPcs}
      <div class="main-game">
        <span class="soft">{t.game.main}</span>
        <PcBadge source={app.main} />
      </div>
    {/if}
    {#if match && !isCurrent({ name: "match" })}
      <button class="score" aria-label={t.nav.match} onclick={() => app.watch(app.main)}>
        <MiniScore {match} />
      </button>
    {:else}
      <p class="game {game}">{t.game[game]}</p>
    {/if}
  </div>
</nav>

<style>
  nav {
    width: 228px;
  }

  .first {
    padding-top: 12px;
  }

  .update {
    color: var(--accent);
  }

  .tools {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    margin: 16px 0;
    overflow-y: auto;
  }

  .tools p {
    padding: 0 20px 4px;
    font-size: 14px;
  }

  .foot {
    margin-top: 10px;
  }

  .main-game {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 8px;
    padding: 0 20px 8px;
    font-size: 14px;
  }

  .score {
    display: block;
    width: 100%;
    padding: 0;
    border: 0;
    background: none;
    cursor: pointer;
  }

  .game {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 52px;
    padding: 0 24px;
    color: #cfc4b6;
    font-size: 15px;
  }

  .game::before {
    width: 10px;
    height: 10px;
    background: #8d8175;
    content: "";
  }

  .connected::before {
    background: #7fcf8f;
  }

  .simulated::before {
    background: var(--accent);
  }
</style>
