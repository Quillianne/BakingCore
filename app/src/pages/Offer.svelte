<script lang="ts" module>
  import type { Readme as ReadmeView } from "../lib/types";

  /** Those already read, by plugin and version. */
  const known = new Map<string, ReadmeView>();
</script>

<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import OfferAction from "../components/OfferAction.svelte";
  import Readme from "../components/Readme.svelte";
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { OfferView } from "../lib/types";

  let { offer }: { offer: OfferView } = $props();

  const t = $derived(app.t.catalog);
  const details = $derived(offer.details);

  async function read(id: string, version: string) {
    const key = `${id} ${version}`;
    const readme = known.get(key) ?? (await api.pluginReadme(id));
    if (readme) known.set(key, readme);
    return readme;
  }
  // The offer is another object each time the catalogue changes.
  const id = $derived(details.id);
  const version = $derived(details.version);
  const reading = $derived(read(id, version));
</script>

<button class="button quiet back" onclick={() => app.open({ name: "catalog" })}>
  <Icon name="back" size={16} />{t.back}
</button>

<header>
  <div>
    <h1>{details.name}</h1>
    <p class="soft">
      {app.t.plugins.by(details.author)} · {details.version} · {details.license}
      {#if offer.downloads !== null}
        · <span title={t.downloadsHint}>{t.downloads(offer.downloads)}</span>
      {/if}
    </p>
  </div>
  {#if offer.repository.startsWith("https://")}
    <button class="button quiet" onclick={() => app.attempt(() => api.openSource(details.id))}>
      {t.source}
    </button>
  {/if}
  <OfferAction {offer} />
</header>
{#if details.description}<p>{details.description}</p>{/if}

{#await reading}
  <p class="soft">{app.t.common.loading}</p>
{:then readme}
  {#if readme}
    <section class="card"><Readme {readme} /></section>
  {:else}
    <p class="soft">{t.noReadme}</p>
  {/if}
{:catch}
  <p class="soft">{t.readmeFailed}</p>
{/await}

<style>
  .back {
    align-self: flex-start;
    margin-left: -14px;
  }

  header {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  header div {
    flex: 1;
    min-width: 0;
  }

  header p {
    margin-top: 4px;
    font-size: 14px;
  }
</style>
