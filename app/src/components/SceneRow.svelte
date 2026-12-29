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
  const inGame = $derived(app.sceneInGame?.key === scene.key);
  const id = $derived(scene.plugin.details.id);
  const editor = $derived(scene.editor);

  const edit = (panel: string) =>
    app.open({
      name: "panel",
      plugin: id,
      page: panel,
      edit: { page: scene.page, variant: scene.variant },
    });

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
    <strong>{app.inLanguage(scene.title)}</strong>
    {#if source}<span class="soft">{t.from(scene.plugin.details.name)}</span>{/if}
  </div>
  {#if editor !== null}
    <button class="button" onclick={() => edit(editor)}>{t.edit}</button>
  {/if}
  <button
    class={["button", { chosen: inGame }]}
    aria-pressed={inGame}
    onclick={() => app.showInGame(inGame ? null : scene)}
  >
    <Icon name="overlays" size={16} />{app.t.inGame.show}
  </button>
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

  .chosen {
    border-color: transparent;
    background: var(--accent);
    color: var(--on-accent);
  }

  .name span {
    font-size: 13px;
  }
</style>
