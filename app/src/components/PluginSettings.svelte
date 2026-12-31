<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { PageView } from "../lib/types";
  import Empty from "./Empty.svelte";
  import PluginFrame from "./PluginFrame.svelte";

  /** The page of settings of a plugin. */
  let { plugin, page }: { plugin: string; page: PageView } = $props();

  async function address(plugin: string, page: string, language: string): Promise<string> {
    const url = new URL(await api.panelUrl(plugin, page));
    url.searchParams.set("language", language);
    return url.href;
  }
  const { name } = $derived(page);
  // The page is another object each time a plugin changes.
  const url = $derived(address(plugin, name, app.locale));
</script>

{#await url then src}
  <PluginFrame {src} title={app.inLanguage(page.title)} />
{:catch}
  <Empty title={app.t.panel.unavailable} text={app.t.panel.unavailableText} />
{/await}
