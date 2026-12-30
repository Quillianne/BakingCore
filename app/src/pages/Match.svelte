<script lang="ts">
  import Columns from "../components/Columns.svelte";
  import Feed from "../components/Feed.svelte";
  import GameSetup from "../components/GameSetup.svelte";
  import Games from "../components/Games.svelte";
  import Icon from "../components/Icon.svelte";
  import OnGame from "../components/OnGame.svelte";
  import Players from "../components/Players.svelte";
  import Poster from "../components/Poster.svelte";
  import Score from "../components/Score.svelte";
  import Simulate from "../components/Simulate.svelte";
  import { app, LOCAL } from "../lib/app.svelte";

  const t = $derived(app.t);
  const here = $derived(app.viewed === LOCAL);
  const match = $derived(app.game.match);
  const live = $derived((here && app.simulation !== null) || app.game.connection === "connected");
</script>

<Columns>
  {#snippet column()}
    {#if match}
      <Score {match} />
    {:else if !here && app.game.connection === "searching"}
      <Poster
        title={t.game.waitingThere(app.pcInText(app.viewed))}
        text={t.game.waitingThereText}
      />
    {:else if live}
      <Poster title={t.match.noMatch} text={t.match.noMatchHint} />
    {:else}
      <GameSetup />
    {/if}
    {#if app.sceneInGame}<OnGame scene={app.sceneInGame} />{/if}
  {/snippet}

  <header class="head">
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
      <button class="button main" onclick={() => app.setMain(app.viewed)}>
        {t.match.makeMain}
      </button>
    </section>
  {/if}
  {#if match}<Players {match} />{/if}
  {#if match || (live && app.feed.length > 0)}<Feed />{/if}
  {#if !app.simulation && !match && here}<Simulate />{/if}
</Columns>

<style>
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
