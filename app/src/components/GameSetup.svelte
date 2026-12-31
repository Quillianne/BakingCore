<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import Empty from "./Empty.svelte";
  import GameFolders from "./GameFolders.svelte";
  import Poster from "./Poster.svelte";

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
  <div class="other"><Empty title={app.t.common.loading} text="" /></div>
{:else if found.length > 0 && off.length < found.length}
  <Poster title={t.waitingTitle} text={`${t.waitingText} ${t.restart}`} golden />
  {#if off.length > 0}
    <div class="other">
      <Empty title={t.otherTitle} text={t.otherText(off.map(({ folder }) => folder).join(", "))}>
        <button class="button main" onclick={enable}>{t.enable}</button>
      </Empty>
    </div>
  {/if}
{:else if off.length > 0}
  <Poster title={reset ? t.resetTitle : t.offTitle} text={reset ? t.resetText : t.offText} golden>
    <button class="button" onclick={enable}>{t.enable}</button>
  </Poster>
{:else if app.system === "macos"}
  <Poster title={t.macTitle} text={t.macText} golden />
{:else}
  <Poster title={t.missingTitle} text={t.missingText} golden>
    <GameFolders />
    <button class="button" onclick={choose}>{t.choose}</button>
  </Poster>
{/if}

<style>
  .other {
    padding: 14px 16px;
    overflow-wrap: anywhere;
  }
</style>
