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
      <Icon name="play" size={16} />{t.start}
    </button>
  </div>
</section>

<style>
  section {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    justify-content: space-between;
    gap: 20px 40px;
  }

  .text {
    flex: 1;
    min-width: 280px;
    max-width: 440px;
  }

  p {
    margin-top: 4px;
  }

  .row {
    align-items: flex-end;
  }

  label {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-weight: 500;
  }
</style>
