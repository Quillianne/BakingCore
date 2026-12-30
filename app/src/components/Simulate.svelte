<script lang="ts">
  import { app } from "../lib/app.svelte";
  import Icon from "./Icon.svelte";

  const t = $derived(app.t.simulation);
  let scenario = $state("player");
  let speed = $state(1);
</script>

<section>
  <div class="text">
    <h2>{t.title}</h2>
    <p class="soft">{t.text}</p>
  </div>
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
    <button class="button chosen" onclick={() => app.simulate({ scenario, speed })}>
      <Icon name="play" size={14} />{t.start}
    </button>
  </div>
</section>

<style>
  section {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    justify-content: space-between;
    gap: 12px 24px;
  }

  .text {
    flex: 1;
    min-width: 260px;
  }

  .row {
    align-items: flex-end;
  }

  label {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12.5px;
  }
</style>
