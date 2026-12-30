<script lang="ts">
  import { api } from "../lib/api";
  import { app, type Scene } from "../lib/app.svelte";

  /** The scene itself, small, as OBS would show it. */
  let { scene }: { scene: Scene } = $props();

  /** The size of the source in OBS. */
  const WIDTH = 1920;
  const HEIGHT = 1080;

  let width = $state(0);
  // The same address, unless it is renewed: the list of plugins changes often.
  const plugin = $derived(scene.plugin.details.id);
  const page = $derived(scene.page);
  const variant = $derived(scene.variant);
  const url = $derived.by(() => {
    void app.renewals;
    return api.sceneUrl(plugin, page, variant);
  });
  const match = $derived(app.stateOf(scene.links[0]?.source ?? app.main).match);
</script>

<div class="preview" bind:clientWidth={width} inert aria-hidden="true">
  {#if !match}<p>{app.t.overlays.waiting}</p>{/if}
  {#await url then src}
    <!-- A foreign page for the app, like those of the panels. -->
    <iframe
      {src}
      title={app.inLanguage(scene.title)}
      style:width="{WIDTH}px"
      style:height="{HEIGHT}px"
      style:transform="scale({width / WIDTH})"
      sandbox="allow-scripts allow-same-origin"
      loading="lazy"
      tabindex="-1"
    ></iframe>
  {:catch}<!-- Only the picture is missing. -->{/await}
</div>

<style>
  .preview {
    position: relative;
    aspect-ratio: 16 / 9;
    overflow: hidden;
    /* Both light and dark overlays can be seen on it. */
    background: #2a313c;
    color: #b4bcc8;
  }

  p {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding: 16px;
    font-size: 15px;
    text-align: center;
  }

  iframe {
    position: absolute;
    top: 0;
    left: 0;
    border: 0;
    transform-origin: 0 0;
    /* Without this, the page would not be transparent. */
    color-scheme: normal;
    pointer-events: none;
  }
</style>
