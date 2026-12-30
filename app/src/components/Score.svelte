<script lang="ts">
  import type { Match } from "../../../sdk/typescript/src/rl.ts";
  import { app } from "../lib/app.svelte";
  import { clockText, teamColors } from "../lib/teams";

  let { match }: { match: Match } = $props();

  const t = $derived(app.t.match);
  const status = $derived.by(() => {
    if (match.savedReplay) return match.paused ? t.replayPaused : t.savedReplay;
    if (match.paused) return t.paused;
    if (match.phase === "playing" && match.clock.overtime) return t.overtime;
    return t.phases[match.phase];
  });
</script>

<section>
  {#each match.teams.slice(0, 2) as team, index (team.number)}
    {const { ground, text } = $derived(teamColors(team))}
    <div class={["team", { last: index === 1 }]} style:background={ground} style:color={text}>
      <h2 class="title">{app.teamName(team.number)}</h2>
      <output>{team.score}</output>
    </div>
  {/each}
  <div class="clock">
    <strong>{clockText(match)}</strong>
    <span>{status}</span>
  </div>
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
  }

  .team {
    padding: 9px 16px 6px;
  }

  .last {
    order: 1;
  }

  h2 {
    display: -webkit-box;
    overflow: hidden;
    font-size: 15px;
    -webkit-box-orient: vertical;
    overflow-wrap: break-word;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  output {
    display: block;
    font: 400 46px/1.25 var(--title);
  }

  .clock {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 5px 16px;
    background: var(--paper);
    color: var(--ink);
    font-size: 12.5px;
    font-weight: 500;
    line-height: 1.2;
    text-align: right;
  }

  .clock strong {
    font: 400 22px/1.3 var(--title);
    font-variant-numeric: tabular-nums;
  }
</style>
