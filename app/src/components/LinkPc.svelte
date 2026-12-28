<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { Allowed } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import PcAllowed from "./PcAllowed.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let address = $state("");
  let code = $state("");
  let allowed = $state<Allowed>({ followGame: true, shareGame: false, acceptCommands: false });
  const t = $derived(app.t.pcs);
  const known = $derived(new Set(app.pcs?.linked.map((pc) => pc.id)));
  const nearby = $derived(app.nearby.filter((pc) => !known.has(pc.id)));

  // Without a search, the address can still be typed.
  $effect(() => {
    app.nearby = [];
    api.searchPcs(true).catch(() => {});
    return () => void api.searchPcs(false).catch(() => {});
  });

  const link = () =>
    app.attempt(async () => {
      await api.linkPc(address, code, allowed);
      app.say(t.linkDone);
    });
</script>

<Dialog
  title={t.linkTitle}
  confirm={t.link}
  disabled={!address.trim() || !code.trim()}
  onconfirm={link}
  {onclose}
>
  <p>{t.linkText}</p>
  <div>
    <p class="soft">{nearby.length > 0 ? t.nearby : t.searching}</p>
    <div class="row">
      {#each nearby as pc (pc.id)}
        <button
          class="button"
          aria-pressed={address === pc.address}
          onclick={() => (address = pc.address)}
        >
          {pc.name}
        </button>
      {/each}
    </div>
  </div>
  <label class="field">
    {t.address}<input type="text" placeholder={t.addressHint} bind:value={address} />
  </label>
  <label class="field">
    {t.code}<input type="text" inputmode="numeric" placeholder="1234-5678" bind:value={code} />
  </label>
  <PcAllowed {allowed} onchange={(next) => (allowed = next)} />
</Dialog>

<style>
  .row {
    margin-top: 6px;
  }

  [aria-pressed="true"] {
    border-color: var(--accent);
  }
</style>
