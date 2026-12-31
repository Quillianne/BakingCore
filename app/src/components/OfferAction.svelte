<script lang="ts">
  import { app } from "../lib/app.svelte";
  import type { OfferView } from "../lib/types";
  import InstallOffer from "./InstallOffer.svelte";

  /** What can be done with a plugin of the catalogue: install it, update it... */
  let { offer }: { offer: OfferView } = $props();

  const t = $derived(app.t.catalog);
  const id = $derived(offer.details.id);
  const installed = $derived(app.plugin(id));
</script>

{#if !installed}
  <InstallOffer plugin={id} text={app.t.install.confirm} main />
{:else if installed.update}
  <InstallOffer plugin={id} text={app.t.install.confirmUpdate} main />
{:else if installed.reviewed}
  <button
    class="button"
    onclick={() => app.follow({ name: "plugin", plugin: id })}
  >
    {t.see}
  </button>
{:else}
  <InstallOffer plugin={id} text={t.useReviewed} />
{/if}
