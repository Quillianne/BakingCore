<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { Allowed, Pcs, Reach } from "../lib/types";
  import PcAllowed from "./PcAllowed.svelte";

  let { pcs }: { pcs: Pcs } = $props();

  let allowed = $state<Allowed>({ followGame: false, shareGame: true, acceptCommands: false });
  const t = $derived(app.t.pcs);
  const time = $derived(new Intl.DateTimeFormat(app.locale, { timeStyle: "short" }));

  const choices = $derived.by(() => {
    const networks = pcs.networks.filter((network) => !network.tailscale);
    const list: { reach: Reach; text: string }[] = [
      { reach: { type: "all" }, text: t.all },
      { reach: { type: "tailscale" }, text: t.tailscale },
      ...networks.map(({ name }) => ({ reach: { type: "network" as const, name }, text: name })),
    ];
    // The chosen network may be gone at the moment.
    if (reach?.type === "network" && !networks.some(({ name }) => name === reach.name)) {
      list.push({ reach, text: reach.name });
    }
    return list;
  });
  let chosen = $state<Reach>({ type: "all" });
  const reach = $derived(pcs.reach ?? chosen);
  const current = $derived(
    choices.findIndex((choice) => JSON.stringify(choice.reach) === JSON.stringify(reach)),
  );
</script>

{#snippet network()}
  <select
    aria-label={t.reach}
    value={current}
    onchange={(event) => {
      chosen = choices[Number(event.currentTarget.value)]?.reach ?? chosen;
      if (pcs.reach) void app.attempt(() => api.reachFrom(chosen));
    }}
  >
    {#each choices as { text }, index (index)}<option value={index}>{text}</option>{/each}
  </select>
{/snippet}

<header class="head"><h2 class="title">{t.open}</h2></header>
<p class="soft">{t.openText}</p>
<section class="card stack">
  {#if pcs.code}
    <div>
      <p class="soft">{t.typeThis}</p>
      {#each pcs.addresses as address (address)}
        <p class="address selectable">{address}</p>
      {:else}
        <p>{pcs.reachProblem ?? t.noNetwork}</p>
      {/each}
    </div>
    <div>
      <output class="selectable">{pcs.code.code}</output>
      <p class="soft">{t.codeText(time.format(pcs.code.expiresAt))}</p>
    </div>
    <div class="row">
      <button class="button" onclick={() => app.attempt(() => api.hideCode())}>
        {t.hideCode}
      </button>
      {@render network()}
    </div>
  {:else}
    <PcAllowed
      {allowed}
      choices={["shareGame", "acceptCommands", "followGame"]}
      onchange={(next) => (allowed = next)}
    />
    <div class="row">
      <button class="button main" onclick={() => app.attempt(() => api.acceptPc(reach, allowed))}>
        {t.showCode}
      </button>
      {@render network()}
    </div>
  {/if}
</section>

<style>
  .address {
    font-weight: 600;
  }

  output {
    font: 400 34px/1.3 var(--title);
    letter-spacing: 0.04em;
  }
</style>
