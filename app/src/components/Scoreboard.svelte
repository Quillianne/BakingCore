<script lang="ts">
  import type { Match, Player, Team } from "../../../sdk/typescript/src/rl.ts";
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
  // Only spectators receive the boost of the players.
  const hasBoost = $derived(match.players.some((player) => "value" in player.car));

  const players = (team: Team) =>
    match.players
      .filter((player) => player.team === team.number)
      .sort((a, b) => b.stats.score - a.stats.score || a.shortcut - b.shortcut);
  const boost = (player: Player) => ("value" in player.car ? player.car.value.boost : null);
</script>

<section class="band board">
  {#each match.teams.slice(0, 2) as team, index (team.number)}
    {const { ground, text } = $derived(teamColors(team))}
    <div
      class={["team", { right: index === 1 }]}
      style:background={ground}
      style:color={text}
    >
      <h2>{app.teamName(team.number)}</h2>
      <output>{team.score}</output>
    </div>
  {/each}
  <div class="clock">
    <strong>{clockText(match)}</strong>
    <span>{status}</span>
  </div>
</section>

<section class="tables">
  {#each match.teams.slice(0, 2) as team (team.number)}
    <div>
      <table>
        <thead>
          <tr>
            <th scope="col"><span class="mark" style:background={teamColors(team).ground}></span>{app.teamName(team.number)}</th>
            {#if hasBoost}<th scope="col">{t.boost}</th>{/if}
            <th scope="col">{t.points}</th>
            <th scope="col">{t.goals}</th>
            <th scope="col">{t.assists}</th>
            <th scope="col">{t.saves}</th>
            <th scope="col">{t.shots}</th>
          </tr>
        </thead>
        <tbody>
          {#each players(team) as player (player.shortcut)}
            <tr>
              <th scope="row" class="selectable">
                {player.name}
                {#if player.shortcut === match.localPlayer}<span class="soft">({t.you})</span>{/if}
              </th>
              {#if hasBoost}<td>{boost(player) ?? "–"}</td>{/if}
              <td>{player.stats.score}</td>
              <td>{player.stats.goals}</td>
              <td>{player.stats.assists}</td>
              <td>{player.stats.saves}</td>
              <td>{player.stats.shots}</td>
            </tr>
          {:else}
            <tr><td class="soft nobody" colspan="7">{t.noPlayers}</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/each}
</section>

<style>
  .board {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 120px minmax(0, 1fr);
    min-height: 68px;
  }

  .team {
    display: flex;
    grid-row: 1;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    min-width: 0;
    padding: 6px var(--side-gap);
  }

  .team.right {
    grid-column: 3;
    flex-direction: row-reverse;
    text-align: right;
  }

  .team h2 {
    display: -webkit-box;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-size: 18px;
    line-height: 1.2;
    -webkit-box-orient: vertical;
    overflow-wrap: break-word;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  output {
    font: 400 40px/1.2 var(--title);
  }

  .clock {
    display: flex;
    grid-row: 1;
    grid-column: 2;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 0 8px;
    background: var(--paper);
    color: var(--ink);
    font-size: 12px;
    font-weight: 500;
    line-height: 1.2;
    text-align: center;
  }

  .clock strong {
    font: 400 24px/1.3 var(--title);
    font-variant-numeric: tabular-nums;
  }

  .tables {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
    gap: 14px 28px;
  }

  .mark {
    display: inline-block;
    width: 8px;
    height: 8px;
    margin-right: 7px;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font-variant-numeric: tabular-nums;
  }

  th,
  td {
    height: 29px;
    padding: 0 0 0 9px;
    font-weight: 400;
    text-align: right;
  }

  th:first-child {
    width: 36%;
    padding-left: 0;
    text-align: left;
    overflow-wrap: anywhere;
  }

  tbody th {
    font-weight: 600;
  }

  tbody th .soft {
    font-size: 12px;
    font-weight: 400;
  }

  thead th {
    height: 26px;
    color: var(--soft);
    font-size: 12px;
  }

  tbody tr {
    border-top: 1px solid var(--line);
  }

  .nobody {
    text-align: left;
  }
</style>
