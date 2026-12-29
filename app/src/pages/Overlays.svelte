<script lang="ts">
  import Empty from "../components/Empty.svelte";
  import EmptyScene from "../components/EmptyScene.svelte";
  import InGame from "../components/InGame.svelte";
  import SceneRow from "../components/SceneRow.svelte";
  import { app } from "../lib/app.svelte";

  const t = $derived(app.t.overlays);
</script>

<h1>{t.title}</h1>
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
