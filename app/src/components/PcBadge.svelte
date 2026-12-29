<script lang="ts">
  import { app } from "../lib/app.svelte";

  /** The PC of a game, with the same colour in the whole app. */
  let { source }: { source: string } = $props();
</script>

<span class="pc" style:--pc={app.pcColor(source)}>{app.pcName(source)}</span>

<style>
  .pc {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    max-width: 100%;
    padding: 2px 11px;
    border-radius: 99px;
    background: color-mix(in srgb, var(--pc) 18%, transparent);
    color: var(--pc);
    font-size: 14px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .pc::before {
    flex: none;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: currentColor;
    content: "";
  }
</style>
