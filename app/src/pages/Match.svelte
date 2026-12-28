<script lang="ts">
  import Empty from "../components/Empty.svelte";
  import Feed from "../components/Feed.svelte";
  import GameSetup from "../components/GameSetup.svelte";
  import Icon from "../components/Icon.svelte";
  import Scoreboard from "../components/Scoreboard.svelte";
  import Simulate from "../components/Simulate.svelte";
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";

  const t = $derived(app.t);
  const live = $derived(app.simulation !== null || app.game.connection === "connected");
</script>

<header class="row">
  <h1>{t.match.title}</h1>
  {#if app.sources.length > 1}
    <label class="row">
      {t.game.source}
      <select
        value={app.sources.find((source) => source.active)?.id}
        onchange={(event) => {
          const source = event.currentTarget.value;
          void app.attempt(() => api.setActiveGame(source));
        }}
      >
        {#each app.sources as { id, name } (id)}
          <option value={id}>{name || t.game.here}</option>
        {/each}
      </select>
    </label>
  {/if}
  {#if app.simulation}
    <button class="button" onclick={() => app.stopSimulation()}>
      <Icon name="stop" size={16} />{t.simulation.stop}
    </button>
  {/if}
</header>

{#if app.game.match}
  <Scoreboard match={app.game.match} />
  <Feed />
{:else if app.otherPc && app.game.connection === "searching"}
  <Empty title={t.game.waitingThere(app.otherPc.name)} text={t.game.waitingThereText} />
{:else if live}
  <Empty title={t.match.noMatch} text={t.match.noMatchHint} />
  {#if app.feed.length > 0}<Feed />{/if}
{:else}
  <GameSetup />
{/if}
{#if !app.simulation && !app.game.match && !app.otherPc}<Simulate />{/if}

<style>
  header {
    justify-content: space-between;
    min-height: 36px;
  }
</style>
