<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import LinkedPc from "../components/LinkedPc.svelte";
  import LinkPc from "../components/LinkPc.svelte";
  import OpenToPcs from "../components/OpenToPcs.svelte";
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

<header class="row">
  <h1>{t.title}</h1>
  <button class="button main" disabled={!app.pcs} onclick={() => (linking = true)}>
    <Icon name="add" size={16} />{t.link}
  </button>
</header>
<p class="soft">{t.intro}</p>

{#if app.pcs}
  {#each app.pcs.linked as pc (pc.id)}
    <LinkedPc {pc} />
  {:else}
    <section class="card"><p class="soft">{t.none}</p></section>
  {/each}
  <OpenToPcs pcs={app.pcs} />
  <section class="card">
    <label class="field">
      {t.thisName}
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
  h1 {
    flex: 1;
  }
</style>
