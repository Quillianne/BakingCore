<script lang="ts">
  import { app } from "../lib/app.svelte";
  import Icon from "./Icon.svelte";
</script>

<!-- Leads back to the page that opened this one. -->
<div class="bar">
  {#if app.previous}
    <button class="button quiet" title={app.t.nav.back} onclick={() => app.back()}>
      <Icon name="back" size={14} />{app.viewName(app.previous)}
    </button>
  {/if}
</div>

<style>
  .bar {
    flex: none;
    padding: 3px 8px;
    border-bottom: 1px solid var(--line);
  }

  .button {
    min-height: 30px;
    padding: 0 10px 0 6px;
  }
</style>
