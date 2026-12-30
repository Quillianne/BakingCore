<script lang="ts">
  import { app, isOnlyEditor, LOCAL, type View } from "../lib/app.svelte";
  import Icon from "./Icon.svelte";
  import PcBadge from "./PcBadge.svelte";
  import Logo from "./Logo.svelte";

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

  function isCurrent(view: View): boolean {
    const current = app.view;
    if (view.name === "panel") {
      return (
        current.name === "panel" && current.plugin === view.plugin && current.page === view.page
      );
    }
    if (current.name === "panel") {
      // An editor is a part of the overlays, since the menu does not have it.
      const panel = app.panels.find(
        ({ plugin, page }) => plugin.details.id === current.plugin && page.name === current.page,
      );
      return view.name === "overlays" && panel !== undefined && isOnlyEditor(panel);
    }
    const isPlugins = current.name === "plugin" || current.name === "catalog";
    return current.name === view.name || (isPlugins && view.name === "plugins");
  }
</script>

{#snippet link(view: View, icon: Simple | "panel", text: string)}
  <button
    class="link"
    aria-current={isCurrent(view) ? "page" : undefined}
    onclick={() => app.open(view)}
  >
    <Icon name={icon} /><span>{text}</span>
  </button>
{/snippet}

<nav>
  <div class="brand"><Logo />BakingCore</div>

  {#each ["match", "overlays", "pcs"] as const as name (name)}
    {@render link({ name }, name, t.nav[name])}
  {/each}

  <div class="tools">
    {#if app.tools.length > 0}
      <p class="soft">{t.nav.panels}</p>
      {#each app.tools as { plugin, page } (`${plugin.details.id}/${page.name}`)}
        {@render link(
          { name: "panel", plugin: plugin.details.id, page: page.name },
          "panel",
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
      <p class="soft">{t.game.main}</p>
      <PcBadge source={app.main} />
    {/if}
    <p class="game {game}">{t.game[game]}</p>
  </div>
</nav>

<style>
  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 220px;
    padding: 18px 12px 12px;
    background: var(--side);
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 8px 18px;
    font: 700 24px/1 var(--title);
  }

  .link {
    display: flex;
    flex: none;
    align-items: center;
    gap: 12px;
    height: 38px;
    padding: 0 12px;
    border: 0;
    border-radius: 8px;
    background: none;
    color: var(--soft);
    font-weight: 500;
    text-align: left;
    cursor: pointer;
  }

  .link span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .link:hover {
    color: var(--text);
  }

  .link[aria-current] {
    background: var(--current);
    color: var(--text);
  }

  .link[aria-current] :global(svg) {
    color: var(--accent);
  }

  .update {
    color: var(--accent);
  }

  .tools {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-height: 0;
    margin: 14px 0;
    overflow-y: auto;
  }

  .tools p {
    padding: 0 12px 4px;
    font-size: 13px;
  }

  .foot {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    margin-top: 10px;
    padding: 12px 12px 2px;
    border-top: 1px solid var(--line);
    font-size: 13px;
  }

  .game {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .game::before {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--soft);
    content: "";
  }

  .connected::before {
    background: var(--good);
  }

  .simulated::before {
    background: var(--accent);
  }
</style>
