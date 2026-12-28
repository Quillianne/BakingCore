<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { Allowed, Pcs, Reach } from "../lib/types";
  import PcAllowed from "./PcAllowed.svelte";

  let { pcs }: { pcs: Pcs } = $props();

  let allowed = $state<Allowed>({ followGame: false, shareGame: true, acceptCommands: false });
  const t = $derived(app.t.pcs);
  const time = $derived(new Intl.DateTimeFormat(app.locale, { timeStyle: "short" }));

  const OFF: Reach | null = null;
  const choices = $derived.by(() => {
    const networks = pcs.networks.filter((network) => !network.tailscale);
    const list: { reach: Reach | null; text: string }[] = [
      { reach: OFF, text: t.off },
      { reach: { type: "all" }, text: t.all },
      { reach: { type: "tailscale" }, text: t.tailscale },
      ...networks.map(({ name }) => ({ reach: { type: "network" as const, name }, text: name })),
    ];
    // The chosen network may be gone at the moment.
    const { reach } = pcs;
    if (reach?.type === "network" && !networks.some(({ name }) => name === reach.name)) {
      list.push({ reach, text: reach.name });
    }
    return list;
  });
  const current = $derived(
    choices.findIndex(({ reach }) => JSON.stringify(reach) === JSON.stringify(pcs.reach)),
  );
</script>

<section class="card stack">
  <div class="line">
    <div>
      <h2>{t.open}</h2>
      {#if !pcs.reach}<p class="soft">{t.openText}</p>{/if}
    </div>
    <select
      aria-label={t.reach}
      value={current}
      onchange={(event) => {
        const reach = choices[Number(event.currentTarget.value)]?.reach ?? null;
        void app.attempt(() => api.openToPcs(reach));
      }}
    >
      {#each choices as { text }, index (index)}<option value={index}>{text}</option>{/each}
    </select>
  </div>

  {#if pcs.reach}
    <div>
      <p class="soft">{t.typeThis}</p>
      {#each pcs.addresses as address (address)}
        <p class="address selectable">{address}</p>
      {:else}
        <p>{pcs.reachProblem ?? t.noNetwork}</p>
      {/each}
    </div>
    {#if pcs.code}
      <div>
        <output class="selectable">{pcs.code.code}</output>
        <p class="soft">{t.codeText(time.format(pcs.code.expiresAt))}</p>
      </div>
      <div>
        <button class="button" onclick={() => app.attempt(() => api.hideCode())}>
          {t.hideCode}
        </button>
      </div>
    {:else}
      <PcAllowed
        {allowed}
        choices={["shareGame", "acceptCommands", "followGame"]}
        onchange={(next) => (allowed = next)}
      />
      <div>
        <button class="button main" onclick={() => app.attempt(() => api.showCode(allowed))}>
          {t.showCode}
        </button>
      </div>
    {/if}
  {/if}
</section>

<style>
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
  }

  .address {
    font-weight: 600;
  }

  output {
    font: 700 52px/1.1 var(--title);
    letter-spacing: 0.04em;
  }
</style>
