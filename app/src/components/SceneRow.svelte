<script lang="ts">
  import { api } from "../lib/api";
  import { app, type Scene } from "../lib/app.svelte";
  import Dialog from "./Dialog.svelte";
  import FollowSelect from "./FollowSelect.svelte";
  import Icon from "./Icon.svelte";
  import LinkRow from "./LinkRow.svelte";

  interface Props {
    scene: Scene;
    /** Says which plugin it comes from. */
    source?: boolean;
  }
  let { scene, source = false }: Props = $props();

  let open = $state<"renew" | "add" | null>(null);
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
  {#if severalLinks}
    <button class="button" onclick={add}><Icon name="add" size={16} />{t.addLink}</button>
  {:else}
    <button class="button quiet" onclick={() => (open = "renew")}>{t.renew}</button>
    <button
      class="button"
      onclick={() => copy(api.sceneUrl(id, scene.page, scene.variant), t.copied)}
    >
      <Icon name="copy" size={16} />{t.copy}
    </button>
  {/if}
</div>
{#if severalLinks}
  {#each scene.links as link (link.id)}<LinkRow {scene} {link} />{/each}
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
{:else if open === "renew"}
  <Dialog
    title={t.renewTitle}
    confirm={t.renew}
    onconfirm={() => copy(api.renewSceneUrl(id, scene.page, scene.variant), t.renewed)}
    onclose={() => (open = null)}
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
