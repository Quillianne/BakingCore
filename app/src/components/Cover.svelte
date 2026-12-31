<script lang="ts" module>
  /** Those already read, by digest. */
  const known = new Map<string, string>();
</script>

<script lang="ts">
  import { api } from "../lib/api";
  import type { OfferView } from "../lib/types";
  import Icon from "./Icon.svelte";

  /** The picture of a plugin in the catalogue, or a plain field if there is none. */
  let { offer, reading }: { offer: OfferView; reading: boolean } = $props();

  let picture = $state<string | null>(null);
  // The offer is another object each time the catalogue changes.
  const id = $derived(offer.details.id);
  const digest = $derived(offer.cover);

  $effect(() => {
    const wanted = digest;
    picture = wanted === null ? null : (known.get(wanted) ?? null);
    // Those that failed are asked again each time the catalogue was read.
    if (wanted === null || picture !== null || reading) return;
    let left = false;
    // Without a network, those that were never read stay plain.
    api.pluginCover(id).then(
      (address) => {
        if (address === null) return;
        known.set(wanted, address);
        if (!left) picture = address;
      },
      () => {},
    );
    return () => (left = true);
  });
</script>

<span>
  {#if picture}
    <img src={picture} alt="" />
  {:else}
    <Icon name="plugins" size={34} />
  {/if}
</span>

<style>
  span {
    position: relative;
    display: grid;
    place-items: center;
    aspect-ratio: 16 / 9;
    background: var(--surface);
    color: var(--soft);
  }

  /* Many pictures have the colour of the page. */
  span::after {
    content: "";
    position: absolute;
    inset: 0;
    border: 1px solid var(--line);
  }

  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
</style>
