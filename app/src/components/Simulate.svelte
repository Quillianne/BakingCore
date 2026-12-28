<script lang="ts">
  import { app } from "../lib/app.svelte";
  import Icon from "./Icon.svelte";

  const t = $derived(app.t.simulation);
  let scenario = $state("player");
  let speed = $state(1);
</script>

<section class="card">
  <h2>{t.title}</h2>
  <p class="soft">{t.text}</p>
  <div class="row">
    <label>
      {t.match}
      <select bind:value={scenario}>
        {#each app.scenarios as name (name)}
          <option value={name}>{t.scenarios[name] ?? name}</option>
        {/each}
      </select>
    </label>
    <label>
      {t.speed}
      <select bind:value={speed}>
        {#each [1, 2, 5, 10] as value (value)}<option {value}>× {value}</option>{/each}
      </select>
    </label>
    <button class="button main" onclick={() => app.simulate({ scenario, speed })}>
      <Icon name="play" size={16} />{t.start}
    </button>
  </div>
</section>

<style>
  p {
    max-width: 60ch;
    margin: 6px 0 16px;
  }

  label {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-right: 6px;
  }
</style>
