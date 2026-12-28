<script lang="ts">
  import { app } from "../lib/app.svelte";
  import type { PluginView } from "../lib/types";
  import Icon from "./Icon.svelte";

  let { plugin }: { plugin: PluginView } = $props();

  const t = $derived(app.t.plugins);
  const status = $derived(plugin.status);
  const text = $derived.by(() => {
    switch (status.type) {
      case "missing":
        return t.missing(status.contract, status.version);
      case "conflict":
        return t.conflict(status.contract, app.plugin(status.with)?.details.name ?? status.with);
      case "wrongSystem":
        return t.wrongSystem;
      case "revoked":
        return t.revoked(status.reason);
      case "restarting":
        return t.restarting;
      case "failed":
        return t.failed;
      default:
        return plugin.problems.length > 0 ? t.problems : null;
    }
  });
  const details = $derived.by(() => {
    if (status.type === "revoked") return [];
    return "reason" in status ? [status.reason] : plugin.problems;
  });
</script>

{#if text}
  <div class="trouble">
    <Icon name="warning" size={18} />
    <div>
      <p>{text}</p>
      {#if details.length > 0}
        <details>
          <summary>{app.t.common.details}</summary>
          {#each details as detail, index (index)}<p class="selectable">{detail}</p>{/each}
        </details>
      {/if}
    </div>
  </div>
{/if}

<style>
  .trouble {
    display: flex;
    gap: 10px;
    padding: 10px 14px;
    border-radius: 8px;
    background: var(--warn-ground);
    font-size: 14px;
  }

  .trouble :global(svg) {
    margin-top: 2px;
  }

  details {
    font-size: 13px;
  }

  details p {
    overflow-wrap: anywhere;
  }
</style>
