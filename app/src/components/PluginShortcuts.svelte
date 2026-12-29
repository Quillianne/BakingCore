<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { PluginView } from "../lib/types";
  import ShortcutField from "./ShortcutField.svelte";

  let { plugin }: { plugin: PluginView } = $props();

  const t = $derived(app.t.shortcuts);

  const change = (name: string, keys: string | null) =>
    app.attempt(() => api.setPluginShortcut(plugin.details.id, name, keys));
</script>

<section class="card stack">
  <div>
    <h2>{t.title}</h2>
    <p class="soft">{t.text}</p>
  </div>
  {#each plugin.shortcuts as { name, title: titles, keys, works } (name)}
    {const title = $derived(app.inLanguage(titles))}
    <div class="shortcut">
      <div class="name">
        <strong>{title}</strong>
        {#if keys && !works}<span class="soft" role="status">{t.taken}</span>{/if}
      </div>
      {#if keys}
        <button
          class="button quiet"
          aria-label={t.removeFor(title)}
          onclick={() => change(name, null)}
        >
          {t.remove}
        </button>
      {/if}
      <ShortcutField value={keys} label={title} onchange={(keys) => change(name, keys)} />
    </div>
  {/each}
</section>

<style>
  p {
    font-size: 14px;
  }

  .shortcut {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .name {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 200px;
  }

  strong {
    font-weight: 600;
  }

  .name span {
    font-size: 13px;
  }
</style>
