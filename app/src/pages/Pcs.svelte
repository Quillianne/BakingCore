<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import LinkedPc from "../components/LinkedPc.svelte";
  import LinkPc from "../components/LinkPc.svelte";
  import OpenToPcs from "../components/OpenToPcs.svelte";
  import Switch from "../components/Switch.svelte";
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";

  let linking = $state(false);
  const t = $derived(app.t.pcs);

  function rename(name: string) {
    void app.attempt(async () => {
      await api.nameThisPc(name);
      app.say(t.saved);
    });
  }
</script>

<header class="head">
  <h1>{t.title}</h1>
  <button class="button main" disabled={!app.pcs || app.pcs.paused} onclick={() => (linking = true)}>
    <Icon name="add" size={16} />{t.link}
  </button>
</header>
<p class="soft">{t.intro}</p>

{#if app.pcs}
  {#if app.pcs.linked.length > 0}
    <div class="band pcs">
      {#each app.pcs.linked as pc (pc.id)}<LinkedPc {pc} />{/each}
    </div>
  {:else}
    <p class="band none">{t.none}</p>
  {/if}
  {#if !app.pcs.paused}<OpenToPcs pcs={app.pcs} />{/if}
  {#if app.pcs.linked.length > 0 || app.pcs.paused}
    <section class="card line">
      <div>
        <h2>{t.connections}</h2>
        <p class="soft">{t.connectionsText}</p>
      </div>
      <Switch
        checked={!app.pcs.paused}
        label={t.connections}
        onchange={(on) => app.attempt(() => api.pausePcs(!on))}
      />
    </section>
  {/if}
  <section class="card">
    <label class="line">
      <span>{t.thisName}</span>
      <input
        type="text"
        value={app.pcs.name}
        onchange={(event) => rename(event.currentTarget.value)}
      />
    </label>
  </section>
{/if}

{#if linking}<LinkPc onclose={() => (linking = false)} />{/if}

<style>
  .pcs {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(400px, 1fr));
    gap: 4px;
    background: var(--ground);
  }

  .none {
    padding: 28px var(--side-gap);
  }

  .line span {
    font: 400 24px/1.2 var(--title);
    text-transform: uppercase;
  }

  .line input {
    width: 260px;
  }

  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
  }
</style>
