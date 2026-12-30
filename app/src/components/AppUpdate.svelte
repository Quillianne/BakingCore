<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";

  const t = $derived(app.t.update);
  const update = $derived(app.update);
  // Without a value, the bar only shows that something goes on.
  const percent = $derived(
    update.type === "downloading" ? (update.percent ?? undefined) : undefined,
  );
  let checking = $state(false);

  async function check() {
    checking = true;
    await app.attempt(async () => {
      const found = await api.checkUpdate();
      if (found.type === "none") app.say(t.none);
    });
    checking = false;
  }
</script>

{#if update.type === "none"}
  <div>
    <button class="button" disabled={checking} onclick={check}>{t.check}</button>
  </div>
{:else if update.type !== "unsupported"}
  <div class="update stack">
    <div>
      <strong>{t.available(update.version)}</strong>
      <p class="soft">{t.text}</p>
    </div>
    {#if update.type === "available"}
      <div class="row">
        <button class="button main" onclick={() => app.attempt(() => api.installUpdate())}>
          {t.install}
        </button>
        <button class="button" onclick={() => app.attempt(() => api.openPage("releases"))}>
          {t.news}
        </button>
      </div>
    {:else}
      <div role="status">
        <p>{update.type === "downloading" ? t.downloading : t.installing}</p>
        <progress max="100" value={percent}></progress>
      </div>
    {/if}
  </div>
{/if}

<style>
  .update {
    --button: var(--ground);
    gap: 12px;
    padding: 16px 18px;
    background: var(--surface);
  }

  progress {
    width: 100%;
    margin-top: 6px;
    accent-color: var(--accent);
  }
</style>
