<script lang="ts">
  import { api } from "../lib/api";
  import { app, type Scene } from "../lib/app.svelte";
  import Dialog from "./Dialog.svelte";
  import FollowSelect from "./FollowSelect.svelte";
  import Icon from "./Icon.svelte";
  import LinkRow from "./LinkRow.svelte";

  /** What can be done with a scene, and its links. */
  let { scene }: { scene: Scene } = $props();

  let open = $state<"renew" | "add" | "remove" | null>(null);
  let name = $state("");
  let follows = $state<string | null>(null);
  const t = $derived(app.t.overlays);
  const inGame = $derived(app.sceneInGame?.key === scene.key);
  const id = $derived(scene.plugin.details.id);
  const editor = $derived(scene.editor);
  // With one PC, there is only one match to show, and one link is enough.
  const severalLinks = $derived(
    app.hasOtherPcs || scene.links.length > 1 || scene.links.some(({ source }) => source !== null),
  );

  function add() {
    name = "";
    follows = app.sources.find(({ active }) => !active)?.id ?? null;
    open = "add";
  }

  const save = () =>
    app.attempt(async () => {
      const { page, variant } = scene;
      await api.addLink({ plugin: id, page, variant }, { id: null, variant, name, source: follows });
      app.say(t.linkAdded);
    });

  const edit = (panel: string) =>
    app.open({
      name: "panel",
      plugin: id,
      page: panel,
      edit: { page: scene.page, variant: scene.variant },
    });

  async function remove() {
    const { page, variant } = scene;
    if (variant === null) return true;
    const wasInGame = inGame;
    return await app.attempt(async () => {
      await api.removeScene(id, page, variant);
      // Nothing is left to show there.
      if (wasInGame) await app.showInGame(null);
      app.say(t.removed);
    });
  }

  async function renew() {
    await copy(api.renewSceneUrl(id, scene.page, scene.variant), t.renewed);
    app.renewals++;
  }

  // The address is never shown, since the screen may be on stream.
  async function copy(address: Promise<string>, message: string) {
    await app.attempt(async () => {
      await api.copyText(await address);
      app.say(message);
    });
  }
</script>

<div class="row">
  {#if editor !== null}
    <button class="button" onclick={() => edit(editor)}>{t.edit}</button>
  {/if}
  {#if !inGame}
    <button class="button" onclick={() => app.showInGame(scene)}>
      <Icon name="overlays" size={14} />{app.t.inGame.show}
    </button>
  {/if}
  {#if severalLinks}
    <button class="button" onclick={add}><Icon name="add" size={14} />{t.addLink}</button>
  {:else}
    <button
      class="button icon"
      aria-label={t.copy}
      title={t.copy}
      onclick={() => copy(api.sceneUrl(id, scene.page, scene.variant), t.copied)}
    >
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
  {/if}
  {#if scene.removable}
    <button class="button" onclick={() => (open = "remove")}>
      <Icon name="remove" size={14} />{t.remove}
    </button>
  {/if}
</div>
{#if severalLinks}
  <div class="links">
    {#each scene.links as link (link.id)}<LinkRow {scene} {link} />{/each}
  </div>
{/if}

{#if open === "add"}
  <Dialog
    title={t.addLink}
    confirm={t.addLink}
    disabled={!name.trim()}
    onconfirm={save}
    onclose={() => (open = null)}
  >
    <p>{t.addLinkText}</p>
    <label class="field">
      {t.linkName}<input type="text" placeholder={t.linkNameHint} bind:value={name} />
    </label>
    <div class="field">
      {t.follows}<FollowSelect source={follows} onchange={(source) => (follows = source)} />
    </div>
  </Dialog>
{:else if open === "remove"}
  <Dialog
    title={t.removeTitle(app.inLanguage(scene.title))}
    confirm={t.remove}
    danger
    onconfirm={remove}
    onclose={() => (open = null)}
  >
    <p>{t.removeText}</p>
  </Dialog>
{:else if open === "renew"}
  <Dialog
    title={t.renewTitle}
    confirm={t.renew}
    onconfirm={renew}
    onclose={() => (open = null)}
  >
    <p>{t.renewText}</p>
  </Dialog>
{/if}

<style>
  .links {
    display: flex;
    flex-basis: 100%;
    flex-direction: column;
    gap: 6px;
  }
</style>
