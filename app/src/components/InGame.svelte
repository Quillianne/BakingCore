<script lang="ts">
  import { api } from "../lib/api";
  import { app, LOCAL } from "../lib/app.svelte";
  import FollowSelect from "./FollowSelect.svelte";
  import ShortcutField from "./ShortcutField.svelte";

  const t = $derived(app.t.inGame);
  const source = $derived(app.settings.inGame.source);
  const place = $derived(app.inGame.place);
  const mac = $derived(app.system === "macos");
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

<section class="card part">
  <h2>{t.title}</h2>
  <div>
    <p role="status">{text}</p>
    {#if place === "failed" && app.inGame.reason}
      <p class="soft selectable">{app.inGame.reason}</p>
    {/if}
  </div>
  {#if hasScene && !app.sceneInGame}
    <div><button class="button" onclick={() => app.showInGame(null)}>{t.hide}</button></div>
  {/if}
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
</section>

<style>
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 20px;
  }

  .line > div:first-child {
    flex: 1;
    min-width: 200px;
  }

  .line p {
    font-size: 13px;
  }
</style>
