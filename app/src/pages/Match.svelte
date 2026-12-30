<script lang="ts">
  import Feed from "../components/Feed.svelte";
  import GameSetup from "../components/GameSetup.svelte";
  import Games from "../components/Games.svelte";
  import Icon from "../components/Icon.svelte";
  import OnGame from "../components/OnGame.svelte";
  import Poster from "../components/Poster.svelte";
  import Scoreboard from "../components/Scoreboard.svelte";
  import Simulate from "../components/Simulate.svelte";
  import { app, LOCAL } from "../lib/app.svelte";

  const t = $derived(app.t);
  const here = $derived(app.viewed === LOCAL);
  const live = $derived((here && app.simulation !== null) || app.game.connection === "connected");
</script>

<header class={["head", { unseen: !app.hasOtherPcs && !app.simulation && !app.game.match }]}>
  <h1>{t.match.title}</h1>
  {#if app.hasOtherPcs}<Games />{/if}
  {#if app.simulation}
    <button class="button" onclick={() => app.stopSimulation()}>
      <Icon name="stop" size={14} />{t.simulation.stop}
    </button>
  {/if}
</header>
{#if app.viewed !== app.main}
  <section class="band notice">
    <p>{t.match.watching(app.pcInText(app.viewed), app.pcInText(app.main))}</p>
    <button class="button main" onclick={() => app.setMain(app.viewed)}>{t.match.makeMain}</button>
  </section>
{/if}

{#if app.game.match}
  <Scoreboard match={app.game.match} />
  <div class="two">
    <Feed />
    {#if app.sceneInGame}<OnGame scene={app.sceneInGame} />{/if}
  </div>
{:else if !here && app.game.connection === "searching"}
  <Poster title={t.game.waitingThere(app.pcInText(app.viewed))} text={t.game.waitingThereText} />
{:else if live}
  <Poster title={t.match.noMatch} text={t.match.noMatchHint} />
  {#if app.feed.length > 0}<Feed />{/if}
{:else}
  <GameSetup />
{/if}
{#if !app.simulation && !app.game.match && here}<Simulate />{/if}

<style>
  .two {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
    align-items: start;
    gap: 14px 28px;
  }

  .notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    padding: 10px var(--side-gap);
  }

  .notice p {
    flex: 1;
    min-width: 260px;
  }
</style>
