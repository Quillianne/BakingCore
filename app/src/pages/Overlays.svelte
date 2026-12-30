<script lang="ts">
  import Empty from "../components/Empty.svelte";
  import EmptyScene from "../components/EmptyScene.svelte";
  import Icon from "../components/Icon.svelte";
  import InGame from "../components/InGame.svelte";
  import SceneRow from "../components/SceneRow.svelte";
  import { app } from "../lib/app.svelte";

  const t = $derived(app.t.overlays);
</script>

<div class="head">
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
</div>
{#if app.scenes.length > 0 || app.panels.length > 0}<InGame />{/if}
{#if app.scenes.length > 0 || app.emptyScenes.length > 0}
  <p class="soft">{t.intro}</p>
  <section class="card stack">
    {#each app.scenes as scene (scene.key)}
      <SceneRow {scene} source />
    {/each}
    {#each app.emptyScenes as { plugin, page } (`${plugin.details.id}/${page.name}`)}
      <EmptyScene {plugin} {page} />
    {/each}
  </section>
{:else}
  <Empty title={t.emptyTitle} text={t.emptyText}>
    <button class="button" onclick={() => app.open({ name: "plugins" })}>{t.seePlugins}</button>
  </Empty>
{/if}

<style>
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  h1 {
    flex: 1;
  }
</style>
