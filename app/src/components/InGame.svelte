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
    grid-template-columns: minmax(0, 3fr) minmax(330px, 2fr);
    align-items: start;
  }

  .about {
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 22px var(--side-gap);
  }

  strong {
    display: block;
    margin-bottom: 4px;
    font: 400 38px/1.15 var(--title);
    text-transform: uppercase;
    overflow-wrap: anywhere;
  }

  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px 20px;
    padding-top: 14px;
    border-top: 1px solid var(--line);
  }

  .line > div:first-child {
    flex: 1;
    min-width: 260px;
  }

  .line p {
    max-width: 70ch;
    font-size: 15px;
  }

  @media (max-width: 1000px) {
    .shown {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
