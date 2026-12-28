<script lang="ts">
  import { app } from "../lib/app.svelte";
  import type { StatusView } from "../lib/types";

  let { status }: { status: StatusView } = $props();

  const tones: Record<StatusView["type"], string> = {
    running: "good",
    starting: "neutral",
    disabled: "neutral",
    restarting: "warn",
    missing: "warn",
    conflict: "warn",
    wrongSystem: "warn",
    failed: "bad",
    revoked: "bad",
  };
</script>

<span class={tones[status.type]}>{app.t.plugins.status[status.type]}</span>

<style>
  span {
    font-size: 13px;
    font-weight: 500;
    white-space: nowrap;
  }

  .good {
    color: var(--good);
  }

  .neutral {
    color: var(--soft);
  }

  .warn {
    color: var(--accent);
  }

  :global([data-theme="light"]) .warn {
    color: #8a5a00;
  }

  .bad {
    color: var(--bad);
  }
</style>
