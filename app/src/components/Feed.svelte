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
    goal?: boolean;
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
          goal: true,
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
          {#if line.goal && line.team}
            <strong class="goal" style:background={line.team.ground} style:color={line.team.text}>
              {line.title}
            </strong>
          {:else}
            <strong>
              {#if line.team}<i style:background={line.team.ground}></i>{/if}{line.title}
            </strong>
          {/if}
          <span>{line.text}</span>
        </li>
      {/each}
    </ol>
  {/if}
</section>

<style>
  p {
    margin-top: 6px;
  }

  ol {
    margin: 10px 0 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    gap: 16px;
    min-height: 38px;
  }

  time {
    width: 66px;
    font-variant-numeric: tabular-nums;
  }

  strong {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 120px;
    min-height: 28px;
    padding: 0 10px;
    background: var(--surface);
    font-size: 15px;
    font-weight: 600;
  }

  .goal {
    font: 400 17px/1.2 var(--title);
  }

  i {
    width: 10px;
    height: 10px;
  }
</style>
