<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import Empty from "./Empty.svelte";

  const t = $derived(app.t.setup);
  const found = $derived(app.installations?.filter((game) => !game.problem) ?? []);
  const off = $derived(found.filter((game) => !game.enabled));

  // The copy of the original is still there, so BakingCore had turned it on.
  const reset = $derived(off.some((game) => game.hasBackup));

  async function enable() {
    for (const { folder } of off) {
      if (!(await app.changeGame(() => api.enableGameApi(folder)))) return;
    }
    app.say(t.enabled);
  }

  const choose = () => app.changeGame(() => api.chooseGameFolder(t.chooseTitle));
</script>

{#if app.installations === null}
  <Empty title={app.t.common.loading} text="" />
{:else if found.length > 0 && off.length < found.length}
  <Empty title={t.waitingTitle} text={`${t.waitingText} ${t.restart}`} />
  {#if off.length > 0}
    <Empty title={t.otherTitle} text={t.otherText(off.map(({ folder }) => folder).join(", "))}>
      <button class="button main" onclick={enable}>{t.enable}</button>
    </Empty>
  {/if}
{:else if off.length > 0}
  <Empty title={reset ? t.resetTitle : t.offTitle} text={reset ? t.resetText : t.offText}>
    <button class="button main" onclick={enable}>{t.enable}</button>
  </Empty>
{:else if app.system === "macos"}
  <Empty title={t.macTitle} text={t.macText} />
{:else}
  <Empty title={t.missingTitle} text={t.missingText}>
    <button class="button main" onclick={choose}>{t.choose}</button>
  </Empty>
{/if}
