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
        <Icon name="close" size={16} />
      </button>
    </div>
  {/if}
</div>

<style>
  .place {
    position: fixed;
    right: 24px;
    bottom: 24px;
    z-index: 1;
    max-width: 440px;
  }

  .notice {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 12px 8px 12px 18px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--raised);
    box-shadow: 0 10px 30px rgb(0 0 0 / 0.3);
  }

  .problem {
    border-color: var(--bad);
    background: var(--bad-ground);
  }

  .button {
    min-height: 24px;
    padding: 0 8px;
  }

  details {
    margin-top: 4px;
    font-size: 13px;
  }

  details p {
    overflow-wrap: anywhere;
  }
</style>
