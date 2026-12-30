<script lang="ts">
  import { app } from "../lib/app.svelte";
  import type { PageView, PluginView } from "../lib/types";

  interface Props {
    plugin: PluginView;
    page: PageView;
  }
  let { plugin, page }: Props = $props();

  const t = $derived(app.t.overlays);
  const editor = $derived(page.editor);
  const open = (panel: string) =>
    app.open({ name: "panel", plugin: plugin.details.id, page: panel, create: page.name });
</script>

<div class="scene">
  <div>
    <h2>{app.inLanguage(page.title)}</h2>
    <p class="soft">{t.nothingMade(plugin.details.name)}</p>
  </div>
  {#if editor !== null}
    <button
      class="button main"
      onclick={() => open(editor)}
    >
      {t.make}
    </button>
  {/if}
</div>

<style>
  .scene {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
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
