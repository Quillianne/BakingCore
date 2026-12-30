<script lang="ts">
  import type { Match } from "../../../sdk/typescript/src/rl.ts";
  import { clockText, teamColors } from "../lib/teams";

  let { match }: { match: Match } = $props();
</script>

<span class="mini">
  {#each match.teams.slice(0, 2) as team, index (team.number)}
    {const { ground, text } = $derived(teamColors(team))}
    <span class={["score", { right: index === 1 }]} style:background={ground} style:color={text}>
      {team.score}
    </span>
  {/each}
  <span class="clock">{clockText(match)}</span>
</span>

<style>
  .mini {
    display: grid;
    grid-template-columns: 56px 1fr 56px;
    height: 52px;
    font: 400 28px/52px var(--title);
    text-align: center;
  }

  .score {
    grid-row: 1;
  }

  .right {
    grid-column: 3;
  }

  .clock {
    grid-row: 1;
    grid-column: 2;
    background: var(--paper);
    color: var(--ink);
    font-size: 22px;
    font-variant-numeric: tabular-nums;
  }
</style>
