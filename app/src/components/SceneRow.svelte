<script lang="ts">
  import { api } from "../lib/api";
  import { app, type Scene } from "../lib/app.svelte";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    scene: Scene;
    /** Says which plugin it comes from. */
    source?: boolean;
  }
  let { scene, source = false }: Props = $props();

  let renewing = $state(false);
  const t = $derived(app.t.overlays);
  const id = $derived(scene.plugin.details.id);

  // The address is never shown, since the screen may be on stream.
  async function copy(address: Promise<string>, message: string) {
    await app.attempt(async () => {
      await api.copyText(await address);
      app.say(message);
    });
  }
</script>

<div class="scene">
  <div class="name">
    <strong>{scene.title}</strong>
    {#if source}<span class="soft">{t.from(scene.plugin.details.name)}</span>{/if}
  </div>
  <button class="button quiet" onclick={() => (renewing = true)}>{t.renew}</button>
  <button class="button" onclick={() => copy(api.sceneUrl(id, scene.page, scene.variant), t.copied)}>
    <Icon name="copy" size={16} />{t.copy}
  </button>
</div>

{#if renewing}
  <Dialog
    title={t.renewTitle}
    confirm={t.renew}
    onconfirm={() => copy(api.renewSceneUrl(id, scene.page, scene.variant), t.renewed)}
    onclose={() => (renewing = false)}
  >
    <p>{t.renewText}</p>
  </Dialog>
{/if}

<style>
  .scene {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .name {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 160px;
  }

  strong {
    font-weight: 600;
  }

  .name span {
    font-size: 13px;
  }
</style>
