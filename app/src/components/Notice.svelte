<script lang="ts">
  import { app } from "../lib/app.svelte";
  import Icon from "./Icon.svelte";
</script>

<div class="place" role="status">
  {#if app.notice}
    <div class={["notice", { problem: app.notice.problem }]}>
      <div>
        <p>{app.notice.text}</p>
        {#if app.notice.problem?.detail}
          <details>
            <summary>{app.t.common.details}</summary>
            <p class="selectable">{app.notice.problem.detail}</p>
          </details>
        {/if}
      </div>
      <button class="button quiet" aria-label={app.t.common.close} onclick={() => app.dismiss()}>
        <Icon name="close" size={14} />
      </button>
    </div>
  {/if}
</div>

<style>
  .place {
    position: fixed;
    right: 16px;
    bottom: 16px;
    z-index: 1;
    max-width: 380px;
  }

  .notice {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 10px 6px 10px 14px;
    background: var(--chosen);
    color: var(--on-chosen);
    font-weight: 500;
  }

  .problem {
    background: var(--bad-ground);
    color: var(--text);
  }

  .button {
    min-height: 24px;
    padding: 0 8px;
    color: inherit;
  }

  details {
    margin-top: 4px;
    font-size: 12.5px;
  }

  details p {
    overflow-wrap: anywhere;
  }
</style>
