<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { Allowed, Pc } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import MiniScore from "./MiniScore.svelte";
  import PcAllowed from "./PcAllowed.svelte";

  let { pc }: { pc: Pc } = $props();

  let open = $state<"edit" | "forget" | null>(null);
  let name = $state("");
  let address = $state("");
  let managing = $state(false);
  const t = $derived(app.t.pcs);
  const connected = $derived(pc.status.type === "connected" ? pc.status : null);
  const status = $derived(app.pcs?.paused ? "paused" : pc.status.type);

  const match = $derived(app.stateOf(pc.source).match);
  /** What travels between the two PCs, in both directions. */
  const summary = $derived.by(() => {
    const { followGame, shareGame, acceptCommands } = pc.allowed;
    const lines: string[] = [];
    if (!followGame) lines.push(t.sums.noReceive);
    else if (connected && !connected.sharesGame) lines.push(t.notShared);
    else lines.push(t.sums.receive);
    if (followGame && connected?.sharesGame && connected.acceptsCommands) lines.push(t.sums.control);
    if (!shareGame) lines.push(t.sums.noGive);
    else lines.push(acceptCommands ? t.sums.giveControl : t.sums.give);
    return lines.join(" ");
  });

  function edit() {
    name = pc.name;
    address = pc.address ?? "";
    open = "edit";
  }

  const save = () =>
    app.attempt(async () => {
      if (address.trim() !== (pc.address ?? "")) {
        await api.movePc(pc.id, address.trim() || null);
      }
      if (name.trim() !== pc.name) await api.renamePc(pc.id, name);
      app.say(t.saved);
    });

  const allow = (allowed: Allowed) => app.attempt(() => api.allowPc(pc.id, allowed));
</script>

<article style:--pc={app.pcColor(pc.source)}>
  <header>
    <div class="about">
      <h2>{pc.name}</h2>
      <span class={["status", { connected: status === "connected" }]}>{t.status[status]}</span>
      <p class="soft">{summary}</p>
    </div>
    {#if match}<div class="score"><MiniScore {match} /></div>{/if}
    {#if pc.allowed.followGame}
      <button class="button" onclick={() => app.watch(pc.source)}>{t.watch}</button>
    {/if}
    <button class="button" aria-expanded={managing} onclick={() => (managing = !managing)}>
      {t.manage}
    </button>
  </header>
  {#if managing}
    <div class="stack">
      <PcAllowed allowed={pc.allowed} onchange={allow} />
      {#each pc.plugins as plugin (plugin)}
        <div class="plugin">
          <span>{t.usesPlugin(app.plugin(plugin)?.details.name ?? plugin)}</span>
          <button class="button" onclick={() => app.attempt(() => api.allowPlugin(pc.id, plugin, false))}>
            {t.removePlugin}
          </button>
        </div>
      {/each}
      <div class="row">
        <button class="button" onclick={edit}>{t.edit}</button>
        <button class="button danger" onclick={() => (open = "forget")}>{t.forget}</button>
      </div>
    </div>
  {/if}
</article>

{#if open === "edit"}
  <Dialog title={pc.name} confirm={t.save} onconfirm={save} onclose={() => (open = null)}>
    <label class="field">{t.name}<input type="text" bind:value={name} /></label>
    <label class="field">
      {t.address}<input type="text" placeholder={t.addressNone} bind:value={address} />
    </label>
  </Dialog>
{:else if open === "forget"}
  <Dialog
    title={t.forgetTitle(pc.name)}
    confirm={t.forget}
    danger
    onconfirm={() => app.attempt(() => api.forgetPc(pc.id))}
    onclose={() => (open = null)}
  >
    <p>{t.forgetText}</p>
  </Dialog>
{/if}

<style>
  article {
    padding: 10px 0;
    border-top: 1px solid var(--line);
  }

  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }

  .about {
    flex: 1;
    min-width: 260px;
  }

  h2 {
    display: inline;
    margin-right: 4px;
    font: inherit;
    font-weight: 600;
    text-transform: none;
  }

  /* The colour of this PC everywhere in the app. */
  h2::before {
    display: inline-block;
    width: 8px;
    height: 8px;
    margin-right: 8px;
    background: var(--pc);
    vertical-align: 0.05em;
    content: "";
  }

  .status {
    color: var(--soft);
    font-size: 12.5px;
  }

  .status.connected {
    color: var(--good);
  }

  .score {
    width: 132px;
    margin-right: 10px;
  }

  .stack {
    gap: 8px;
    padding: 10px 0 4px 16px;
  }

  .plugin {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
  }
</style>
