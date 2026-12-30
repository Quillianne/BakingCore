<script lang="ts">
  import { api } from "../lib/api";
  import { app, type Scene } from "../lib/app.svelte";
  import ScenePreview from "./ScenePreview.svelte";

  /** The overlay above the game, with what is useful during a match. */
  let { scene }: { scene: Scene } = $props();

  const t = $derived(app.t.inGame);
  const place = $derived(app.inGame.place);
  const isShown = $derived(place === "shown" || place === "fullScreen");
</script>

<section>
  <h2>{t.title}</h2>
  <div class="scene">
    <ScenePreview {scene} />
    <div>
      <strong>{app.inLanguage(scene.title)}</strong>
      <div class="row">
        <button
          class="button main"
          disabled={!isShown}
          title={t.edit}
          onclick={() => app.attempt(() => api.editInGame(!app.inGame.editing))}
        >
          {app.inGame.editing ? t.done : app.t.overlays.edit}
        </button>
        <button class="button" onclick={() => app.showInGame(null)}>{t.hide}</button>
      </div>
    </div>
  </div>
</section>

<style>
  .scene {
    display: grid;
    grid-template-columns: 132px minmax(0, 1fr);
    align-items: center;
    gap: 12px;
    margin-top: 6px;
  }

  strong {
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .row {
    margin-top: 6px;
  }
</style>
