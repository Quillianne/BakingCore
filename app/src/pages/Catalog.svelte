<script lang="ts">
  import Empty from "../components/Empty.svelte";
  import InstallOffer from "../components/InstallOffer.svelte";
  import PluginTabs from "../components/PluginTabs.svelte";
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { OfferView } from "../lib/types";

  let search = $state("");
  let reading = $state(false);
  const t = $derived(app.t.catalog);
  const offers = $derived(app.catalog.offers);

  /** Case and accents do not matter. */
  const plain = (text: string) =>
    text
      .normalize("NFD")
      .replace(/\p{M}/gu, "")
      .toLowerCase();

  const found = $derived.by(() => {
    const words = plain(search).split(/\s+/);
    const matches = ({ details }: OfferView) => {
      const text = plain(`${details.name} ${details.author} ${details.description} ${details.id}`);
      return words.every((word) => text.includes(word));
    };
    return (offers ?? [])
      .filter(matches)
      .sort((a, b) => a.details.name.localeCompare(b.details.name, app.locale));
  });

  async function read() {
    reading = true;
    await app.attempt(() => api.refreshCatalog());
    reading = false;
  }

  // The app reads it when it starts, but the network may have been missing.
  if (app.catalog.open && !app.catalog.offers) void read();
</script>

<PluginTabs>
  {#if app.catalog.open}
    <button class="button" disabled={reading} onclick={read}>
      {reading ? app.t.common.loading : t.refresh}
    </button>
  {/if}
</PluginTabs>

{#if !app.catalog.open}
  <Empty title={t.closedTitle} text={t.closedText} />
{:else if offers}
  <p class="soft">{t.intro}</p>
  <input type="text" placeholder={t.search} aria-label={t.search} bind:value={search} />
  {#each found as { details, repository } (details.id)}
    {const installed = $derived(app.plugin(details.id))}
    <article class="card">
      <div class="text">
        <h2>{details.name}</h2>
        <p class="soft">{app.t.plugins.by(details.author)} · {details.version}</p>
        {#if details.description}<p>{details.description}</p>{/if}
      </div>
      {#if repository.startsWith("https://")}
        <button
          class="button quiet"
          onclick={() => app.attempt(() => api.openSource(details.id))}
        >
          {t.source}
        </button>
      {/if}
      {#if !installed}
        <InstallOffer plugin={details.id} text={app.t.install.confirm} main />
      {:else if installed.update}
        <InstallOffer plugin={details.id} text={app.t.install.confirmUpdate} main />
      {:else if installed.reviewed}
        <button
          class="button"
          onclick={() => app.open({ name: "plugin", plugin: details.id })}
        >
          {t.see}
        </button>
      {:else}
        <InstallOffer plugin={details.id} text={t.useReviewed} />
      {/if}
    </article>
  {:else}
    <p class="soft">{search.trim() ? t.nothingFound : t.empty}</p>
  {/each}
{:else if !reading}
  <Empty title={t.unreadTitle} text={t.unreadText} />
{/if}

<style>
  article {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 16px 20px;
  }

  .text {
    flex: 1;
    min-width: 0;
    margin-right: 10px;
  }

  h2 {
    font-size: 20px;
  }

  h2 + p {
    margin-bottom: 4px;
    font-size: 14px;
  }
</style>
