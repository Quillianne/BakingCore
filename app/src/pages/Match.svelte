<script lang="ts">
  import Feed from "../components/Feed.svelte";
  import GameSetup from "../components/GameSetup.svelte";
  import Games from "../components/Games.svelte";
  import Icon from "../components/Icon.svelte";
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
      <Icon name="stop" size={16} />{t.simulation.stop}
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
  <Feed />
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
  .notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 20px;
    padding: 14px var(--side-gap);
  }

  .notice p {
    flex: 1;
    min-width: 260px;
  }
</style>
