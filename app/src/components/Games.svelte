<script lang="ts">
  import { app } from "../lib/app.svelte";
  import PcBadge from "./PcBadge.svelte";

  const t = $derived(app.t.match);

  function summary(source: string) {
    const { connection, match } = app.stateOf(source);
    if (connection !== "connected") return { score: "–", text: t.closed };
    if (!match) return { score: "–", text: t.noneYet };
    const [left, right] = match.teams;
    return { score: `${left?.score ?? 0} – ${right?.score ?? 0}`, text: t.phases[match.phase] };
  }
</script>

<div class="games">
  {#each app.sources as { id, active } (id)}
    {const { score, text } = $derived(summary(id))}
    <button
      class="card"
      aria-pressed={app.viewed === id}
      style:--pc={app.pcColor(id)}
      onclick={() => (app.viewing = id)}
    >
      <span class="row">
        <PcBadge source={id} />
        {#if active}<span class="main">{app.t.game.main}</span>{/if}
      </span>
      <strong>{score}</strong>
      <span class="soft">{text}</span>
    </button>
  {/each}
</div>
{#if app.viewed !== app.main}
  <section class="card notice" style:--pc={app.pcColor(app.viewed)}>
    <p>{t.watching(app.pcInText(app.viewed), app.pcInText(app.main))}</p>
    <button class="button main" onclick={() => app.setMain(app.viewed)}>{t.makeMain}</button>
  </section>
{/if}

<style>
  .games {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: var(--gap);
  }

  .games button {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    padding: 14px 16px;
    text-align: left;
    cursor: pointer;
  }

  .games button:hover {
    border-color: var(--soft);
  }

  .games button[aria-pressed="true"] {
    border-color: var(--pc);
    box-shadow: inset 0 0 0 1px var(--pc);
  }

  .games strong {
    font: 700 30px/1.2 var(--title);
  }

  span.main {
    padding: 2px 8px;
    border-radius: 6px;
    background: var(--accent);
    color: var(--on-accent);
    font-size: 12.5px;
    font-weight: 600;
  }

  .notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 20px;
    padding: 14px 20px;
    border-left: 5px solid var(--pc);
  }

  .notice p {
    flex: 1;
    min-width: 260px;
  }
</style>
