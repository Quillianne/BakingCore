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
    <Icon name="add" size={14} />{t.link}
  </button>
</header>
<p class="soft">{t.intro}</p>

{#if app.pcs}
  {#if app.pcs.linked.length > 0}
    <div>{#each app.pcs.linked as pc (pc.id)}<LinkedPc {pc} />{/each}</div>
  {:else}
    <p>{t.none}</p>
  {/if}
  {#if !app.pcs.paused}<OpenToPcs pcs={app.pcs} />{/if}
  {#if app.pcs.linked.length > 0 || app.pcs.paused}
    <section class="card part">
      <h2>{t.connections}</h2>
      <div class="line">
        <p class="soft">{t.connectionsText}</p>
        <Switch
          checked={!app.pcs.paused}
          label={t.connections}
          onchange={(on) => app.attempt(() => api.pausePcs(!on))}
        />
      </div>
    </section>
  {/if}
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
{/if}

{#if linking}<LinkPc onclose={() => (linking = false)} />{/if}

<style>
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
