<script lang="ts">
  import Empty from "../components/Empty.svelte";
  import Feed from "../components/Feed.svelte";
  import GameSetup from "../components/GameSetup.svelte";
  import Games from "../components/Games.svelte";
  import Icon from "../components/Icon.svelte";
  import Scoreboard from "../components/Scoreboard.svelte";
  import Simulate from "../components/Simulate.svelte";
  import { app, LOCAL } from "../lib/app.svelte";

  const t = $derived(app.t);
  const here = $derived(app.viewed === LOCAL);
  const live = $derived((here && app.simulation !== null) || app.game.connection === "connected");
</script>

<header class="row">
  <h1>{t.match.title}</h1>
  {#if app.simulation}
    <button class="button" onclick={() => app.stopSimulation()}>
      <Icon name="stop" size={16} />{t.simulation.stop}
    </button>
  {/if}
</header>
{#if app.hasOtherPcs}<Games />{/if}

{#if app.game.match}
  <Scoreboard match={app.game.match} />
  <Feed />
{:else if !here && app.game.connection === "searching"}
  <Empty title={t.game.waitingThere(app.pcInText(app.viewed))} text={t.game.waitingThereText} />
{:else if live}
  <Empty title={t.match.noMatch} text={t.match.noMatchHint} />
  {#if app.feed.length > 0}<Feed />{/if}
{:else}
  <GameSetup />
{/if}
{#if !app.simulation && !app.game.match && here}<Simulate />{/if}

<style>
  header {
    justify-content: space-between;
    min-height: 36px;
  }
</style>
