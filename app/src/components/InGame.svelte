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

  const text = $derived.by(() => {
    if (place === "off") return mac ? t.chooseMac : t.choose;
    if (app.inGame.editing) return t.editing;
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
    {#if place !== "off"}
      <div class="row">
        <button class="button quiet" onclick={() => app.showInGame(null)}>{t.hide}</button>
        <button
          class="button main"
          disabled={!isShown}
          onclick={() => app.attempt(() => api.editInGame(!app.inGame.editing))}
        >
          {app.inGame.editing ? t.done : t.edit}
        </button>
      </div>
    {/if}
  </div>
  {#if place !== "off" && (app.hasOtherPcs || source !== LOCAL)}
    <div class="line">
      <div>{app.t.overlays.follows}</div>
      <FollowSelect {source} onchange={(source) => app.followInGame(source)} />
    </div>
  {/if}
  {#if place !== "off"}
    <div class="line">
      <div>
        {t.shortcut}
        <p class="soft">{app.inGame.shortcut ? t.shortcutText : t.shortcutTaken}</p>
      </div>
      <ShortcutField
        value={app.settings.inGame.shortcut}
        label={t.shortcut}
        onchange={(shortcut) => app.setInGameShortcut(shortcut)}
      />
    </div>
  {/if}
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
