<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { Allowed, Pc } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import PcAllowed from "./PcAllowed.svelte";

  let { pc }: { pc: Pc } = $props();

  let open = $state<"edit" | "forget" | null>(null);
  let name = $state("");
  let address = $state("");
  const t = $derived(app.t.pcs);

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

<article class="card stack">
  <header>
    <h2>{pc.name}</h2>
    <span class={["soft", { connected: pc.status.type === "connected" }]}>
      {t.status[pc.status.type]}
    </span>
  </header>
  {#if pc.status.type === "connected" && pc.allowed.followGame && !pc.status.sharesGame}
    <p class="soft">{t.notShared}</p>
  {/if}
  <PcAllowed allowed={pc.allowed} onchange={allow} />
  <div class="row">
    <button class="button" onclick={edit}>{t.edit}</button>
    <button class="button danger" onclick={() => (open = "forget")}>{t.forget}</button>
  </div>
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
  header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 16px;
  }

  .connected {
    color: var(--good);
  }
</style>
