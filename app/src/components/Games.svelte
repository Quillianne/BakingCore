<script lang="ts">
  import { app } from "../lib/app.svelte";
  
  const t = $derived(app.t.match);

  function summary(source: string) {
    const { connection, match } = app.stateOf(source);
    if (connection !== "connected") return { score: "–", text: t.closed };
    if (!match) return { score: "–", text: t.noneYet };
    const [left, right] = match.teams;
    return { score: `${left?.score ?? 0} – ${right?.score ?? 0}`, text: match.savedReplay ? t.savedReplay : t.phases[match.phase] };
  }
</script>

{#each app.sources as { id, active } (id)}
  {const { score, text } = $derived(summary(id))}
  <button
    class="button"
    aria-pressed={app.viewed === id}
    title={active ? `${text} · ${app.t.game.main}` : text}
    style:--pc={app.pcColor(id)}
    onclick={() => (app.viewing = id)}
  >
    <span class="pc">{app.pcName(id)}</span>
    <strong>{score}</strong>
  </button>
{/each}

<style>
  .button {
    gap: 12px;
  }

  .pc {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .pc::before {
    width: 10px;
    height: 10px;
    background: var(--pc);
    content: "";
  }

  strong {
    font: 400 20px/1 var(--title);
    font-variant-numeric: tabular-nums;
  }
</style>
