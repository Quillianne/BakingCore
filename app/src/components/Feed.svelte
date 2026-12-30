<script lang="ts">
  import type { GameEvent, PlayerRef } from "../../../sdk/typescript/src/rl.ts";
  import { app } from "../lib/app.svelte";
  import { teamColors, type TeamColors } from "../lib/teams";

  const t = $derived(app.t.events);
  const time = $derived(new Intl.DateTimeFormat(app.locale, { timeStyle: "medium" }));

  function colors(player: PlayerRef | null): TeamColors | undefined {
    const team = app.game.match?.teams.find((team) => team.number === player?.team);
    return team && teamColors(team);
  }

  interface Line {
    title: string;
    text: string;
    team?: TeamColors | undefined;
  }

  function describe(event: GameEvent): Line {
    switch (event.type) {
      case "matchStarted":
        return { title: t.started, text: "" };
      case "matchEnded":
        return {
          title: t.ended,
          text: event.data.winner === null ? "" : t.won(app.teamName(event.data.winner)),
        };
      case "goalScored": {
        const { scorer, assister, speed } = event.data;
        const parts = [
          scorer?.name,
          assister && t.assist(assister.name),
          speed > 0 && `${Math.round(speed)} km/h`,
        ];
        return {
          title: t.goal,
          text: parts.filter(Boolean).join(" · "),
          team: colors(scorer),
        };
      }
      case "crossbarHit":
        return {
          title: t.crossbar,
          text: event.data.lastTouch?.name ?? "",
          team: colors(event.data.lastTouch),
        };
      case "statEarned": {
        const { label, stat, player, other } = event.data;
        return {
          title: label || stat,
          text: [player?.name, other?.name].filter(Boolean).join(" → "),
          team: colors(player),
        };
      }
      case "playerJoined":
        return { title: event.data.name, text: t.joined };
      case "playerLeft":
        return { title: event.data.name, text: t.left };
      default:
        return { title: event.type, text: "" };
    }
  }
</script>

<section>
  <h2>{app.t.match.feed}</h2>
  {#if app.feed.length === 0}
    <p class="soft">{app.t.match.feedEmpty}</p>
  {:else}
    <ol>
      {#each app.feed as { number, event } (number)}
        {const line = $derived(describe(event))}
        <li>
          <time class="soft">{time.format(event.at)}</time>
          <i style:background={line.team?.ground}></i>
          <strong>{line.title}</strong>
          <span>{line.text}</span>
        </li>
      {/each}
    </ol>
  {/if}
</section>

<style>
  ol {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    gap: 9px;
    min-height: 28px;
  }

  li + li {
    border-top: 1px solid var(--line);
  }

  time {
    flex: none;
    font-variant-numeric: tabular-nums;
  }

  i {
    flex: none;
    width: 8px;
    height: 8px;
  }

  strong {
    flex: none;
    font-weight: 600;
  }

  span {
    min-width: 0;
    overflow-wrap: anywhere;
  }
</style>
