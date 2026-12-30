<script lang="ts" module>
  /** What was looked at last, as long as the app is open. */
  let chosen = $state<string | null>(null);
</script>

<script lang="ts">
  import Columns from "../components/Columns.svelte";
  import Empty from "../components/Empty.svelte";
  import EmptyScene from "../components/EmptyScene.svelte";
  import Icon from "../components/Icon.svelte";
  import InGame from "../components/InGame.svelte";
  import SceneActions from "../components/SceneActions.svelte";
  import ScenePreview from "../components/ScenePreview.svelte";
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";

  const t = $derived(app.t);
  const empty = $derived(
    app.emptyScenes.map((one) => ({ ...one, key: `${one.plugin.details.id}/${one.page.name}` })),
  );
  const waiting = $derived(empty.find(({ key }) => key === chosen));
  const scene = $derived(
    waiting
      ? undefined
      : (app.scenes.find(({ key }) => key === chosen) ?? app.sceneInGame ?? app.scenes[0]),
  );
  /** Nothing else to show, so the first one to make. */
  const toMake = $derived(waiting ?? (scene ? undefined : empty[0]));
  const inGame = $derived(scene !== undefined && scene.key === app.sceneInGame?.key);
  const isShown = $derived(app.inGame.place === "shown" || app.inGame.place === "fullScreen");
</script>

{#snippet item(key: string, title: string, text: string, current: boolean)}
  <button class="item" aria-current={current ? "true" : undefined} onclick={() => (chosen = key)}>
    <strong>{title}</strong>
    <span class="soft">{text}</span>
  </button>
{/snippet}

<Columns list>
  {#snippet column()}
    <h1 class="unseen">{t.overlays.title}</h1>
    {#each app.scenes as { key, title, plugin } (key)}
      {@render item(
        key,
        app.inLanguage(title),
        key === app.sceneInGame?.key ? t.inGame.title : plugin.details.name,
        key === scene?.key,
      )}
    {/each}
    {#each empty as { key, page, plugin } (key)}
      {@render item(key, app.inLanguage(page.title), plugin.details.name, key === toMake?.key)}
    {/each}
    <div class="makers">
      {#each app.makers as { plugin, page } (`${plugin.details.id}/${page.name}`)}
        <button
          class="button"
          onclick={() =>
            app.open({
              name: "panel",
              plugin: plugin.details.id,
              page: page.editor ?? "",
              create: page.name,
            })}
        >
          <Icon name="add" size={14} />
          <span>
            {app.makers.length > 1 ? t.overlays.makeWith(plugin.details.name) : t.overlays.make}
          </span>
        </button>
      {/each}
    </div>
  {/snippet}

  {#if scene}
    <section class="scene stack">
      <header class="head">
        <h2 class="title">{app.inLanguage(scene.title)}</h2>
        <span class="soft">{t.overlays.from(scene.plugin.details.name)}</span>
      </header>
      <div class="picture">{#key scene.key}<ScenePreview {scene} />{/key}</div>
      <div class="row">
        {#if inGame}
          <button
            class="button main"
            disabled={!isShown}
            onclick={() => app.attempt(() => api.editInGame(!app.inGame.editing))}
          >
            {app.inGame.editing ? t.inGame.done : t.inGame.edit}
          </button>
          <button class="button" onclick={() => app.showInGame(null)}>{t.inGame.hide}</button>
        {/if}
        {#key scene.key}<SceneActions {scene} />{/key}
      </div>
    </section>
  {:else if toMake}
    <section class="scene stack"><EmptyScene plugin={toMake.plugin} page={toMake.page} /></section>
  {:else}
    <Empty title={t.overlays.emptyTitle} text={t.overlays.emptyText}>
      <button class="button" onclick={() => app.open({ name: "plugins" })}>
        {t.overlays.seePlugins}
      </button>
    </Empty>
  {/if}
  {#if scene || app.panels.length > 0}<InGame />{/if}
  {#if scene}<p class="soft">{t.overlays.intro}</p>{/if}
</Columns>

<style>
  .makers {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    padding: 10px 16px;
  }

  .makers .button {
    max-width: 100%;
  }

  .makers span {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  /* What can be done with it stays in sight below. */
  .picture {
    width: min(100%, 85vh, 760px);
  }

  .scene {
    gap: 10px;
  }
</style>
