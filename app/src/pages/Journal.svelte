<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { Entry } from "../lib/types";

  const ALL = "";
  /** No plugin can have this name, since it has no dot. */
  const APP = "app";

  const t = $derived(app.t.journal);
  let source = $state(ALL);
  let troubleOnly = $state(false);

  const time = $derived(new Intl.DateTimeFormat(app.locale, { timeStyle: "medium" }));
  const sources = $derived(
    [...new Set(app.journal.flatMap((entry) => entry.plugin ?? []))].sort(),
  );
  const shown = $derived(
    app.journal
      .filter((entry) => source === ALL || (entry.plugin ?? APP) === source)
      .filter((entry) => !troubleOnly || entry.level !== "info")
      .reverse(),
  );

  const nameOf = (plugin: string) => app.plugin(plugin)?.details.name ?? plugin;
  const line = ({ at, level, plugin, text }: Entry) =>
    `${new Date(at).toISOString()} ${level} ${plugin ?? "BakingCore"}: ${text}`;

  const copy = () =>
    app.attempt(async () => {
      await api.copyText(shown.map(line).reverse().join("\n"));
      app.say(app.t.common.copied);
    });
</script>

<header class="head"><h1>{t.title}</h1></header>
<p class="soft">{t.intro}</p>
<div class="row">
  <select aria-label={t.filter} bind:value={source}>
    <option value={ALL}>{t.all}</option>
    <option value={APP}>{t.app}</option>
    {#each sources as plugin (plugin)}<option value={plugin}>{nameOf(plugin)}</option>{/each}
  </select>
  <label><input type="checkbox" bind:checked={troubleOnly} />{t.troubleOnly}</label>
  <button class="button" disabled={shown.length === 0} onclick={copy}>
    <Icon name="copy" size={14} />{app.t.common.copy}
  </button>
</div>

<section class="card selectable">
  {#each shown as entry (entry.number)}
    <div class="entry {entry.level}">
      <time class="soft">{time.format(entry.at)}</time>
      <span class="level">{t.levels[entry.level]}</span>
      <span class="text">
        <strong>{entry.plugin ? nameOf(entry.plugin) : "BakingCore"}</strong>
        {entry.text}
      </span>
    </div>
  {:else}
    <p class="soft">{t.empty}</p>
  {/each}
</section>

<style>
  label {
    display: flex;
    flex: 1;
    margin-left: 8px;
    align-items: center;
    gap: 8px;
  }

  input {
    width: 16px;
    height: 16px;
    margin: 0;
    accent-color: var(--accent);
  }

  .entry {
    display: grid;
    grid-template-columns: auto 62px 1fr;
    align-items: baseline;
    gap: 12px;
    padding: 5px 0;
    font-size: 13px;
  }

  .entry + .entry {
    border-top: 1px solid var(--line);
  }

  time {
    font-variant-numeric: tabular-nums;
  }

  .level {
    font-weight: 600;
  }

  .warning .level {
    color: var(--accent-text);
  }

  .error .level {
    color: var(--bad);
  }

  .text {
    overflow-wrap: anywhere;
  }

  strong {
    margin-right: 4px;
    font-weight: 600;
  }
</style>
