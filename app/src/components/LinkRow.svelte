<script lang="ts">
  import { api } from "../lib/api";
  import { app, type Scene } from "../lib/app.svelte";
  import type { LinkView } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import FollowSelect from "./FollowSelect.svelte";
  import Icon from "./Icon.svelte";

  let { scene, link }: { scene: Scene; link: LinkView } = $props();

  let open = $state<"renew" | "remove" | null>(null);
  const t = $derived(app.t.overlays);
  const plugin = $derived(scene.plugin.details.id);
  const id = $derived({ plugin, page: scene.page, variant: scene.variant });

  const change = (changes: Partial<LinkView>) =>
    app.attempt(() => api.changeLink(id, { ...link, ...changes }));

  const remove = () =>
    app.attempt(async () => {
      if (link.id !== null) await api.removeLink(plugin, link.id);
    });

  // The address is never shown, since the screen may be on stream.
  const copy = (renew: boolean) =>
    app.attempt(async () => {
      const { page, variant } = scene;
      const address =
        link.id === null
          ? await (renew ? api.renewSceneUrl : api.sceneUrl)(plugin, page, variant)
          : await (renew ? api.renewLinkUrl : api.linkUrl)(plugin, link.id);
      if (renew) app.renewals++;
      await api.copyText(address);
      app.say(renew ? t.renewed : t.copied);
    });
</script>

<div class="address" style:--pc={app.pcColor(link.source ?? app.main)}>
  {#if link.id === null}
    <strong class="name">{t.mainLink}</strong>
  {:else}
    <input
      class="name"
      type="text"
      aria-label={t.linkName}
      value={link.name}
      onchange={(event) => {
        const name = event.currentTarget.value.trim();
        if (name) void change({ name });
        else event.currentTarget.value = link.name;
      }}
    />
  {/if}
  <FollowSelect source={link.source} onchange={(source) => change({ source })} />
  <button class="button icon" aria-label={t.copy} title={t.copy} onclick={() => copy(false)}>
    <Icon name="copy" size={15} />
  </button>
  <button
    class="button icon"
    aria-label={t.renew}
    title={t.renew}
    onclick={() => (open = "renew")}
  >
    <Icon name="renew" size={15} />
  </button>
  {#if link.id !== null}
    <button
      class="button icon"
      aria-label={t.removeLink}
      title={t.removeLink}
      onclick={() => (open = "remove")}
    >
      <Icon name="remove" size={15} />
    </button>
  {/if}
</div>

{#if open === "renew"}
  <Dialog
    title={t.renewTitle}
    confirm={t.renew}
    onconfirm={() => copy(true)}
    onclose={() => (open = null)}
  >
    <p>{t.renewText}</p>
  </Dialog>
{:else if open === "remove"}
  <Dialog
    title={t.removeLinkTitle(link.name)}
    confirm={t.removeLink}
    danger
    onconfirm={remove}
    onclose={() => (open = null)}
  >
    <p>{t.removeLinkText}</p>
  </Dialog>
{/if}

<style>
  .address {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--line);
  }

  /* A long name of PC is cut rather than the line. */
  .address > :global(select) {
    min-width: 0;
  }

  /* The same square as next to the name of the PC. */
  .address::before {
    flex: none;
    width: 8px;
    height: 8px;
    background: var(--pc);
    content: "";
  }

  .name {
    flex: 1;
    min-width: 90px;
    font-weight: 600;
  }

  input.name:not(:hover, :focus) {
    border-color: transparent;
    background: none;
  }

  input.name {
    margin-left: -10px;
    padding: 0 8px;
  }
</style>
