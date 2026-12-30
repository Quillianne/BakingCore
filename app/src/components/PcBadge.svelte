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
    gap: 8px;
    max-width: 100%;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .pc::before {
    flex: none;
    width: 10px;
    height: 10px;
    background: var(--pc);
    content: "";
  }
</style>
