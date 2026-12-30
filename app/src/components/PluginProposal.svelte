<script lang="ts">
  import { api } from "../lib/api";
  import { app, LOCAL } from "../lib/app.svelte";
  import type { PlanView } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import PluginAccess from "./PluginAccess.svelte";

  /**
   * Another PC asks for a plugin. One choice installs it and lets that PC use it.
   * Never during a match, since the dialog covers the app.
   */
  const playing = $derived.by(() => {
    const { match } = app.stateOf(LOCAL);
    return match !== null && !match.savedReplay && !["ended", "podium"].includes(match.phase);
  });
  /** Those to install from a file first, which the dialog would prevent. */
  let postponed = $state.raw<string[]>([]);
  const waiting = $derived(
    (app.pcs?.linked ?? [])
      .flatMap((pc) => pc.proposed.map((plugin) => ({ pc, plugin })))
      .filter(({ plugin }) => app.plugin(plugin) || !postponed.includes(plugin)),
  );
  const key = $derived(waiting[0] && `${waiting[0].pc.id}/${waiting[0].plugin}`);
  const installed = $derived(waiting[0] && app.plugin(waiting[0].plugin));

  const t = $derived(app.t.pcs.proposal);
  /** What installing it takes. `null` when there is nothing to install. */
  let plan = $state.raw<PlanView | null>(null);
  let ready = $state(false);

  /** The catalogue may have changed since it was last read. */
  async function look({ pc, plugin }: (typeof waiting)[number]) {
    ready = false;
    plan = await api.planPlugin(plugin).catch(() => null);
    if (!plan) {
      await api.refreshCatalog().catch(() => null);
      plan = await api.planPlugin(plugin).catch(() => null);
    }
    // Already allowed, with nothing to install: there is nothing to ask.
    if (!plan && app.plugin(plugin) && pc.plugins.includes(plugin)) {
      await api.allowPlugin(pc.id, plugin, true).catch(() => null);
      return;
    }
    ready = true;
  }

  $effect(() => {
    if (!key) ready = false;
    if (key && !playing && !app.inDialog && waiting[0]) void look(waiting[0]);
  });

  async function accept({ pc, plugin }: (typeof waiting)[number]) {
    const first = plan?.install[0]?.details;
    if (first && !(await app.install(first))) {
      // What it takes may have changed, and has to be shown again.
      await look({ pc, plugin });
      return false;
    }
    return app.attempt(() => api.allowPlugin(pc.id, plugin, true));
  }

  const refuse = (pc: string, plugin: string) =>
    plan || app.plugin(plugin)
      ? app.attempt(() => api.allowPlugin(pc, plugin, false))
      : (postponed = [...postponed, plugin]);
</script>

{#if waiting[0] && ready && !playing}
  {const { pc, plugin } = $derived(waiting[0])}
  {const first = $derived(plan?.install[0])}
  {const name = $derived(first?.details.name ?? installed?.details.name ?? plugin)}
  {const others = $derived(plan?.install.slice(1) ?? [])}
  {#key key}
    <Dialog
      title={t.title(pc.name, name)}
      confirm={first ? (first.replaces ? t.update : t.install) : t.allow}
      cancel={first || installed ? t.refuse : t.later}
      disabled={!first && !installed}
      onconfirm={() => accept({ pc, plugin })}
      onclose={() => refuse(pc.id, plugin)}
      onconfirmed={() => {}}
    >
      {#if first}
        {#if first.details.description}<p>{first.details.description}</p>{/if}
        <PluginAccess plugin={first.details} />
        {#if others.length > 0}
          <p>{app.t.install.others} {others.map(({ details }) => details.name).join(", ")}</p>
        {/if}
        <p class="soft">{app.t.install.reviewed}</p>
      {:else if !installed}
        <p>{t.notFound}</p>
      {/if}
      <p>{t.text(pc.name)}</p>
    </Dialog>
  {/key}
{/if}
