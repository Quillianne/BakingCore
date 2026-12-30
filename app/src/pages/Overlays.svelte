<script lang="ts">
  import Empty from "../components/Empty.svelte";
  import EmptyScene from "../components/EmptyScene.svelte";
  import Icon from "../components/Icon.svelte";
  import InGame from "../components/InGame.svelte";
  import SceneCard from "../components/SceneCard.svelte";
  import { app } from "../lib/app.svelte";

  const t = $derived(app.t.overlays);
  /** The one above the game is already at the top. */
  const others = $derived(app.scenes.filter(({ key }) => key !== app.sceneInGame?.key));
</script>

<header class="head">
  <h1>{t.title}</h1>
  {#each app.makers as { plugin, page } (`${plugin.details.id}/${page.name}`)}
    <button
      class="button main"
      onclick={() =>
        app.open({
          name: "panel",
          plugin: plugin.details.id,
          page: page.editor ?? "",
          create: page.name,
        })}
    >
      <Icon name="add" size={16} />
      {app.makers.length > 1 ? t.makeWith(plugin.details.name) : t.make}
    </button>
  {/each}
</header>
{#if app.scenes.length > 0 || app.panels.length > 0}<InGame />{/if}
{#if app.scenes.length > 0 || app.emptyScenes.length > 0}
  {#if others.length + app.emptyScenes.length > 0}
    <section class="scenes">
      {#each others as scene (scene.key)}
        <SceneCard {scene} source />
      {/each}
      {#each app.emptyScenes as { plugin, page } (`${plugin.details.id}/${page.name}`)}
        <EmptyScene {plugin} {page} />
      {/each}
    </section>
  {/if}
  <p class="soft">{t.intro}</p>
{:else}
  <Empty title={t.emptyTitle} text={t.emptyText}>
    <button class="button" onclick={() => app.open({ name: "plugins" })}>{t.seePlugins}</button>
  </Empty>
{/if}

<style>
  .scenes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(330px, 1fr));
    gap: 32px 24px;
  }
</style>
