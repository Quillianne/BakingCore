<script lang="ts">
  import type { Match, Player, Team } from "../../../sdk/typescript/src/rl.ts";
  import { app } from "../lib/app.svelte";
  import { teamColors } from "../lib/teams";

  let { match }: { match: Match } = $props();

  const t = $derived(app.t.match);
  // Only spectators receive the boost of the players.
  const hasBoost = $derived(match.players.some((player) => "value" in player.car));

  const players = (team: Team) =>
    match.players
      .filter((player) => player.team === team.number)
      .sort((a, b) => b.stats.score - a.stats.score || a.shortcut - b.shortcut);
  const boost = (player: Player) => ("value" in player.car ? player.car.value.boost : null);
</script>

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
  .tables {
    display: grid;
    gap: 14px;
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
