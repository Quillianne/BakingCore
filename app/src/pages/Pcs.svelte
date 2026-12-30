<script lang="ts" module>
  /** What was looked at last: a linked PC, or one of the two below. */
  let chosen = $state<string | null>(null);
  const ACCEPT = "accept";
  const HERE = "here";
</script>

<script lang="ts">
  import Columns from "../components/Columns.svelte";
  import Icon from "../components/Icon.svelte";
  import LinkedPc from "../components/LinkedPc.svelte";
  import LinkPc from "../components/LinkPc.svelte";
  import OpenToPcs from "../components/OpenToPcs.svelte";
  import Switch from "../components/Switch.svelte";
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";

  let linking = $state(false);
  const t = $derived(app.t.pcs);
  const linked = $derived(app.pcs?.linked ?? []);
  const paused = $derived(app.pcs?.paused ?? false);
  const shown = $derived.by(() => {
    if (linked.some(({ id }) => id === chosen) || chosen === HERE || (chosen === ACCEPT && !paused)) return chosen;
    return linked[0]?.id ?? (paused ? HERE : ACCEPT);
  });
  const pc = $derived(linked.find(({ id }) => id === shown));

  function rename(name: string) {
    void app.attempt(async () => {
      await api.nameThisPc(name);
      app.say(t.saved);
    });
  }
</script>

{#snippet item(id: string, title: string, text: string)}
  <button class="item" aria-current={shown === id ? "true" : undefined} onclick={() => (chosen = id)}>
    <strong>{title}</strong>
    <span class="soft">{text}</span>
  </button>
{/snippet}

<Columns list>
  {#snippet column()}
    <h1 class="unseen">{t.title}</h1>
    {#if app.pcs}
      {#each linked as { id, name, status } (id)}
        {@render item(id, name, t.status[paused ? "paused" : status.type])}
      {/each}
      {#if !paused}{@render item(ACCEPT, t.open, t.withCode)}{/if}
      {@render item(HERE, app.t.game.here, app.pcs.name)}
    {/if}
    <div class="link-one">
      <button class="button main" disabled={!app.pcs || paused} onclick={() => (linking = true)}>
        <Icon name="add" size={14} />{t.link}
      </button>
    </div>
  {/snippet}

  {#if app.pcs}
    {#if pc}
      {#key pc.id}<LinkedPc {pc} />{/key}
    {:else if shown === ACCEPT}
      <OpenToPcs pcs={app.pcs} />
      <p class="soft card">{t.intro}</p>
    {:else}
      <header class="head"><h2 class="title">{app.t.game.here}</h2></header>
      <section class="card part">
        <h2 id="this-name">{t.thisName}</h2>
        <div>
          <input
            type="text"
            aria-labelledby="this-name"
            value={app.pcs.name}
            onchange={(event) => rename(event.currentTarget.value)}
          />
        </div>
      </section>
      {#if linked.length > 0 || paused}
        <section class="card part">
          <h2>{t.connections}</h2>
          <div class="line">
            <p class="soft">{t.connectionsText}</p>
            <Switch
              checked={!paused}
              label={t.connections}
              onchange={(on) => app.attempt(() => api.pausePcs(!on))}
            />
          </div>
        </section>
      {/if}
    {/if}
  {/if}
</Columns>

{#if linking}<LinkPc onclose={() => (linking = false)} />{/if}

<style>
  .link-one {
    padding: 10px 16px;
  }

  input {
    width: 200px;
  }

  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
  }
</style>
