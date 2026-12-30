<script lang="ts">
  import { api } from "../lib/api";
  import { app, LOCAL } from "../lib/app.svelte";
  import FollowSelect from "./FollowSelect.svelte";
  import SceneActions from "./SceneActions.svelte";
  import ScenePreview from "./ScenePreview.svelte";
  import ShortcutField from "./ShortcutField.svelte";

  const t = $derived(app.t.inGame);
  const source = $derived(app.settings.inGame.source);
  const place = $derived(app.inGame.place);
  const mac = $derived(app.system === "macos");
  const isShown = $derived(place === "shown" || place === "fullScreen");
  const scene = $derived(app.sceneInGame);
  const hasScene = $derived(app.settings.inGame.scene !== null);

  const text = $derived.by(() => {
    if (app.inGame.menu) return t.menuOpen;
    if (app.inGame.editing) return t.editing;
    if (place === "failed" || place === "fullScreen") return t.places[place];
    if (!hasScene || place === "off") return mac ? t.chooseMac : t.choose;
    if (!app.sceneInGame) return t.places.noScene;
    if (place === "waiting" && mac) return t.waitingMac;
    if (place === "shown" && app.simulation) return t.onScreen;
    return t.places[place];
  });
</script>

<section class={["band", { shown: scene }]}>
  {#if scene}<ScenePreview {scene} />{/if}
  <div class="about">
    <div>
      {#if scene}
        <h2 class="unseen">{t.title}</h2>
        <strong>{app.inLanguage(scene.title)}</strong>
      {:else}
        <h2>{t.title}</h2>
      {/if}
      <p role="status">{text}</p>
      {#if place === "failed" && app.inGame.reason}
        <p class="soft selectable">{app.inGame.reason}</p>
      {/if}
    </div>
    {#if hasScene}
      <div class="row">
        <button
          class="button main"
          disabled={!isShown || !scene}
          onclick={() => app.attempt(() => api.editInGame(!app.inGame.editing))}
        >
          {app.inGame.editing ? t.done : t.edit}
        </button>
        <button class="button quiet" onclick={() => app.showInGame(null)}>{t.hide}</button>
      </div>
    {/if}
    {#if scene}<SceneActions {scene} />{/if}
    {#if hasScene && (app.hasOtherPcs || source !== LOCAL)}
      <div class="line">
        <span>{app.t.overlays.follows}</span>
        <FollowSelect {source} onchange={(source) => app.followInGame(source)} />
      </div>
    {/if}
    <div class="line">
      <div>
        {t.menu}
        <p class="soft">{app.inGame.shortcut ? t.menuText : t.shortcutTaken}</p>
      </div>
      <div class="row">
        <button
          class="button"
          disabled={place !== "shown"}
          onclick={() => app.attempt(() => api.openInGameMenu(!app.inGame.menu))}
        >
          {app.inGame.menu ? t.done : t.openMenu}
        </button>
        <ShortcutField
          value={app.settings.inGame.shortcut}
          label={t.shortcut}
          onchange={(shortcut) => app.setInGameShortcut(shortcut)}
        />
      </div>
    </div>
  </div>
</section>

<style>
  .shown {
    display: grid;
    grid-template-columns: min(300px, 38%) minmax(0, 1fr);
    align-items: start;
    gap: 20px;
  }

  section {
    padding: 16px var(--side-gap);
  }

  .about {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  strong {
    display: block;
    font: 400 20px/1.3 var(--title);
    text-transform: uppercase;
    overflow-wrap: anywhere;
  }

  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 20px;
    padding-top: 10px;
    border-top: 1px solid var(--line);
  }

  .line > div:first-child {
    flex: 1;
    min-width: 200px;
  }

  .line p {
    max-width: 70ch;
    font-size: 13px;
  }
</style>
