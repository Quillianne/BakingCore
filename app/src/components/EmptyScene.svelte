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

<header class="head"><h2 class="title">{app.inLanguage(page.title)}</h2></header>
<p class="soft">{t.nothingMade(plugin.details.name)}</p>
{#if editor !== null}
  <div>
    <button class="button main" onclick={() => open(editor)}>{t.make}</button>
  </div>
{/if}
