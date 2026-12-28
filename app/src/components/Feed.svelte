<script lang="ts">
  import type { GameEvent, PlayerRef } from "../../../sdk/typescript/src/rl.ts";
  import { app } from "../lib/app.svelte";

  const t = $derived(app.t.events);
  const time = $derived(new Intl.DateTimeFormat(app.locale, { timeStyle: "medium" }));

  function teamName(number: number): string {
    const team = app.game.match?.teams.find((team) => team.number === number);
    return team?.name || (number === 0 ? app.t.match.blue : app.t.match.orange);
  }

  function color(player: PlayerRef | null): string | undefined {
    return app.game.match?.teams.find((team) => team.number === player?.team)?.primaryColor;
  }

  interface Line {
    title: string;
    text: string;
    color?: string | undefined;
  }

  function describe(event: GameEvent): Line {
    switch (event.type) {
      case "matchStarted":
        return { title: t.started, text: "" };
      case "matchEnded":
        return {
          title: t.ended,
          text: event.data.winner === null ? "" : t.won(teamName(event.data.winner)),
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
          color: color(scorer),
        };
      }
      case "crossbarHit":
        return {
          title: t.crossbar,
          text: event.data.lastTouch?.name ?? "",
          color: color(event.data.lastTouch),
        };
      case "statEarned": {
        const { label, stat, player, other } = event.data;
        return {
          title: label || stat,
          text: [player?.name, other?.name].filter(Boolean).join(" → "),
          color: color(player),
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

<section class="card">
  <h2>{app.t.match.feed}</h2>
  {#if app.feed.length === 0}
    <p class="soft">{app.t.match.feedEmpty}</p>
  {:else}
    <ol>
      {#each app.feed as { number, event } (number)}
        {const line = $derived(describe(event))}
        <li>
          <time class="soft">{time.format(event.at)}</time>
          <span class="mark" style:background={line.color ?? "var(--line)"}></span>
          <strong>{line.title}</strong>
          <span class="soft">{line.text}</span>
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
    gap: 10px;
    padding: 6px 0;
  }

  time {
    font-size: 13px;
    font-variant-numeric: tabular-nums;
  }

  .mark {
    width: 10px;
    height: 10px;
    border-radius: 3px;
  }

  strong {
    font-weight: 600;
  }
</style>
