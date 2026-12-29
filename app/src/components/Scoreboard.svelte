<script lang="ts">
  import type { Match, Player, Team } from "../../../sdk/typescript/src/rl.ts";
  import { app } from "../lib/app.svelte";

  let { match }: { match: Match } = $props();

  const t = $derived(app.t.match);
  const clock = $derived.by(() => {
    const seconds = Math.abs(match.clock.seconds);
    const time = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
    return match.clock.overtime ? `+${time}` : time;
  });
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

<section class="card board">
  {#each match.teams.slice(0, 2) as team, index (team.number)}
    <div class={["team", { right: index === 1 }]} style:--team={team.primaryColor}>
      <span class="mark"></span>
      <h2>{app.teamName(team.number)}</h2>
      <output>{team.score}</output>
    </div>
  {/each}
  <div class="clock">
    <strong>{clock}</strong>
    <span class="soft">{status}</span>
  </div>
</section>

<section class="tables">
  {#each match.teams.slice(0, 2) as team (team.number)}
    <div class="card" style:--team={team.primaryColor}>
      <table>
        <thead>
          <tr>
            <th scope="col"><span class="mark"></span>{app.teamName(team.number)}</th>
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
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    gap: 24px;
    padding: 0;
    overflow: hidden;
  }

  .team {
    display: flex;
    grid-row: 1;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-width: 0;
    padding: 18px 24px;
  }

  .team.right {
    grid-column: 3;
    flex-direction: row-reverse;
    text-align: right;
  }

  .team h2 {
    flex: 1;
    overflow: hidden;
    font-size: 24px;
    text-overflow: ellipsis;
  }

  .mark {
    display: inline-block;
    width: 10px;
    height: 10px;
    margin-right: 8px;
    border-radius: 3px;
    background: var(--team);
  }

  .team .mark {
    flex: none;
    width: 16px;
    height: 16px;
    margin: 0;
    border-radius: 4px;
  }

  output {
    font: 700 72px/1 var(--title);
  }

  .clock {
    display: flex;
    grid-row: 1;
    grid-column: 2;
    flex-direction: column;
    align-items: center;
    min-width: 130px;
  }

  .clock strong {
    font: 700 44px/1 var(--title);
    font-variant-numeric: tabular-nums;
  }

  .tables {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(330px, 1fr));
    gap: var(--gap);
  }

  .tables .card {
    padding: 8px 16px;
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font-variant-numeric: tabular-nums;
  }

  th,
  td {
    padding: 7px 0 7px 8px;
    font-weight: 400;
    text-align: right;
  }

  th:first-child {
    width: 40%;
    padding-left: 0;
    text-align: left;
    overflow-wrap: anywhere;
  }

  tbody th {
    font-weight: 600;
  }

  thead th {
    color: var(--soft);
    font-size: 13px;
  }

  tbody tr {
    border-top: 1px solid var(--line);
  }

  .nobody {
    text-align: left;
  }
</style>
