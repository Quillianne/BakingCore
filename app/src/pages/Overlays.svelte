<script lang="ts">
  import Empty from "../components/Empty.svelte";
  import InGame from "../components/InGame.svelte";
  import SceneRow from "../components/SceneRow.svelte";
  import { app } from "../lib/app.svelte";

  const t = $derived(app.t.overlays);
</script>

<h1>{t.title}</h1>
{#if app.scenes.length > 0}
  <InGame />
  <p class="soft">{t.intro}</p>
  <section class="card stack">
    {#each app.scenes as scene (scene.key)}
      <SceneRow {scene} source />
    {/each}
  </section>
{:else}
  <Empty title={t.emptyTitle} text={t.emptyText}>
    <button class="button" onclick={() => app.open({ name: "plugins" })}>{t.seePlugins}</button>
  </Empty>
{/if}
