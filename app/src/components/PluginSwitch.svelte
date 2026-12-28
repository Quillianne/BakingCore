<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { PluginView } from "../lib/types";
  import Switch from "./Switch.svelte";

  let { plugin }: { plugin: PluginView } = $props();
  let busy = $state(false);

  // Stopping a plugin takes a moment, since it may have work to save.
  async function change(enabled: boolean) {
    busy = true;
    await app.attempt(() => api.setPluginEnabled(plugin.details.id, enabled));
    busy = false;
  }
</script>

<Switch
  checked={plugin.enabled}
  disabled={busy}
  label={app.t.plugins.enable(plugin.details.name)}
  onchange={change}
/>
