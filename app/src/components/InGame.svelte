<script lang="ts">
  import { api } from "../lib/api";
  import { app, LOCAL } from "../lib/app.svelte";
  import FollowSelect from "./FollowSelect.svelte";
  import ShortcutField from "./ShortcutField.svelte";

  const t = $derived(app.t.inGame);
  const source = $derived(app.settings.inGame.source);
  const place = $derived(app.inGame.place);
  const mac = $derived(app.system === "macos");
  const isShown = $derived(place === "shown" || place === "fullScreen");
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

<section class="card stack">
  <div class="line">
    <div>
      <h2>{t.title}</h2>
      {#if app.sceneInGame}<strong>{app.inLanguage(app.sceneInGame.title)}</strong>{/if}
      <p class="soft" role="status">{text}</p>
      {#if place === "failed" && app.inGame.reason}
        <p class="soft selectable">{app.inGame.reason}</p>
      {/if}
    </div>
    {#if hasScene}
      <div class="row">
        <button class="button quiet" onclick={() => app.showInGame(null)}>{t.hide}</button>
        <button
          class="button main"
          disabled={!isShown || !app.sceneInGame}
          onclick={() => app.attempt(() => api.editInGame(!app.inGame.editing))}
        >
          {app.inGame.editing ? t.done : t.edit}
        </button>
      </div>
    {/if}
  </div>
  {#if hasScene && (app.hasOtherPcs || source !== LOCAL)}
    <div class="line">
      <div>{app.t.overlays.follows}</div>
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
    gap: 12px 20px;
  }

  .line > :first-child {
    flex: 1;
    min-width: 260px;
  }

  .line p {
    font-size: 14px;
  }

  strong {
    font-weight: 600;
  }
</style>
