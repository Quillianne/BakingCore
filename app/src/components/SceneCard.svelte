<script lang="ts">
  import { app, type Scene } from "../lib/app.svelte";
  import SceneActions from "./SceneActions.svelte";
  import ScenePreview from "./ScenePreview.svelte";

  interface Props {
    scene: Scene;
    /** Says which plugin it comes from. */
    source?: boolean;
  }
  let { scene, source = false }: Props = $props();
</script>

<article class="scene">
  <ScenePreview {scene} />
  <div>
    <h2>{app.inLanguage(scene.title)}</h2>
    {#if source}<p class="soft">{app.t.overlays.from(scene.plugin.details.name)}</p>{/if}
  </div>
  <SceneActions {scene} />
</article>

<style>
  article {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }

  h2 {
    font: inherit;
    font-weight: 600;
    text-transform: none;
  }

  p {
    font-size: 13px;
  }
</style>
