<script lang="ts">
  import Empty from "../components/Empty.svelte";
  import OfferAction from "../components/OfferAction.svelte";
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

  async function read(asked: boolean) {
    reading = true;
    await app.attempt(async () => {
      const isNew = await api.refreshCatalog();
      if (asked) app.say(isNew ? t.refreshed : t.nothingNew);
    });
    reading = false;
  }

  // The app reads it when it starts, but the network may have been missing.
  if (app.catalog.open && !app.catalog.offers) void read(false);
</script>

<PluginTabs>
  {#if app.catalog.open}
    <button class="button" disabled={reading} onclick={() => read(true)}>
      {reading ? app.t.common.loading : t.refresh}
    </button>
  {/if}
</PluginTabs>

{#if !app.catalog.open}
  <Empty title={t.closedTitle} text={t.closedText} />
{:else if offers}
  <p class="soft">{t.intro}</p>
  <input type="text" placeholder={t.search} aria-label={t.search} bind:value={search} />
  <div>
    {#each found as offer (offer.details.id)}
      {const { details, downloads } = $derived(offer)}
      <article>
        <div class="text">
          <h2>{details.name}</h2>
          <p class="soft">
            {app.t.plugins.by(details.author)} · {details.version}
            {#if downloads !== null}
              · <span title={t.downloadsHint}>{t.downloads(downloads)}</span>
            {/if}
          </p>
          {#if details.description}<p>{details.description}</p>{/if}
        </div>
        <button
          class="button quiet"
          onclick={() => app.open({ name: "offer", plugin: details.id })}
        >
          {t.more}
        </button>
        <OfferAction {offer} />
      </article>
    {:else}
      <p class="soft">{search.trim() ? t.nothingFound : t.empty}</p>
    {/each}
  </div>
{:else if !reading}
  <Empty title={t.unreadTitle} text={t.unreadText} />
{/if}

<style>
  /* As wide as the page, without its margins. */
  input {
    width: auto;
  }

  article {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 58px;
    padding: 8px 0;
    border-top: 1px solid var(--line);
  }

  .text {
    flex: 1;
    min-width: 0;
    margin-right: 10px;
  }

  h2 + p {
    font-size: 12.5px;
  }
</style>
