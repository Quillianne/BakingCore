<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { PlanView } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import PluginAccess from "./PluginAccess.svelte";

  /** Installs a plugin of the catalogue, or updates it. */
  let { plugin, text, main = false }: { plugin: string; text: string; main?: boolean } = $props();

  let plan = $state<PlanView | null>(null);
  const t = $derived(app.t.install);

  const look = () =>
    app.attempt(async () => {
      plan = await api.planPlugin(plugin);
    });

  async function install(asked: PlanView) {
    const details = asked.install[0]?.details;
    const done = details !== undefined && (await app.install(details));
    // What it takes may have changed, and has to be shown again before a retry.
    if (!done) plan = await api.planPlugin(plugin).catch(() => null);
    return done;
  }
</script>

<button class={["button", { main }]} onclick={look}>{text}</button>

{#if plan}
  {const shown = $derived(plan)}
  {const [first, ...others] = $derived(plan.install)}
  {#if first}
    {const { details, replaces } = $derived(first)}
    <Dialog
      title={replaces ? t.updateOffer(details.name) : t.title(details.name)}
      confirm={replaces ? t.confirmUpdate : t.confirm}
      onconfirm={() => install(shown)}
      onclose={() => (plan = null)}
    >
      <p class="soft">
        {app.t.plugins.by(details.author)} · {details.version} · {details.license}
      </p>
      {#if replaces}
        <p>{t.updateText(replaces, details.version)}</p>
      {:else if details.description}
        <p>{details.description}</p>
      {/if}
      <PluginAccess plugin={details} />
      {#if others.length > 0}
        <div>
          <h3>{t.others}</h3>
          {#each others as { details: other, replaces: old } (other.id)}
            <details>
              <summary>
                <strong>{other.name}</strong>
                <span class="soft">
                  {app.t.plugins.by(other.author)} · {old ? `${old} → ` : ""}{other.version}
                </span>
              </summary>
              {#if other.description}<p>{other.description}</p>{/if}
              <PluginAccess plugin={other} />
            </details>
          {/each}
        </div>
      {/if}
      {#if shown.enable.length > 0}
        <p>
          {t.enable(shown.enable.map((id) => app.plugin(id)?.details.name ?? id).join(", "))}
        </p>
      {/if}
      <p class="soft">{t.reviewed}</p>
    </Dialog>
  {/if}
{/if}

<style>
  h3 {
    margin-bottom: 4px;
    font-size: 15px;
    font-weight: 600;
  }

  details p {
    margin: 4px 0;
  }

  details[open] {
    margin-bottom: 10px;
  }
</style>
