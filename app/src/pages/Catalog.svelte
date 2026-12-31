<script lang="ts">
  import Cover from "../components/Cover.svelte";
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
  <div class="offers">
    {#each found as offer (offer.details.id)}
      {const { details, downloads } = $derived(offer)}
      {const look = () => app.open({ name: "offer", plugin: details.id })}
      <article>
        <!-- The name leads to the same page, and is enough for the keyboard. -->
        <button class="cover" tabindex="-1" aria-hidden="true" onclick={look}>
          <Cover {offer} {reading} />
        </button>
        <header>
          <div>
            <h2><button onclick={look}>{details.name}</button></h2>
            <p class="soft">
              {app.t.plugins.by(details.author)} · {details.version}
              {#if downloads !== null}
                · <span title={t.downloadsHint}>{t.downloads(downloads)}</span>
              {/if}
            </p>
          </div>
          <OfferAction {offer} />
        </header>
        {#if details.description}
          <p class="description" title={details.description}>{details.description}</p>
        {/if}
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

  .offers {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 330px), 1fr));
    gap: 26px 20px;
  }

  article {
    min-width: 0;
  }

  .cover {
    display: block;
    width: 100%;
    padding: 0;
    border: 0;
    background: none;
    cursor: pointer;
  }

  header {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    margin-top: 10px;
  }

  header div {
    flex: 1;
    min-width: 0;
  }

  h2 {
    font-size: 15px;
  }

  h2 button {
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    text-align: left;
    overflow-wrap: anywhere;
    cursor: pointer;
  }

  h2 + p {
    font-size: 12.5px;
  }

  /* The page of the plugin has the rest. */
  .description {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    margin-top: 6px;
    overflow-wrap: anywhere;
  }
</style>
