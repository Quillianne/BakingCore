<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import Logo from "../components/Logo.svelte";
  import Tools from "../components/Tools.svelte";
  import { en } from "../lib/i18n/en";
  import { fr } from "../lib/i18n/fr";
  import type { MenuPanel, MenuView, SceneId } from "../lib/types";
  import { ask, follow } from "./window";

  let view = $state.raw<MenuView | null>(null);
  let chosen = $state<string | null>(null);
  /** The panels that led to this one, if the user did not choose it among the tools. */
  let trail = $state.raw<string[]>([]);
  /** Panels stay open behind the others, and while the menu is closed. */
  let opened = $state.raw<MenuPanel[]>([]);

  const t = $derived(view?.language === "fr" ? fr : en);
  const panels = $derived(view?.panels ?? []);
  /** The settings have no place here: only their plugin opens them. */
  const shown = $derived(panels.filter((panel) => !panel.isSettings));
  const current = $derived(panels.find(({ address }) => address === chosen) ?? shown[0]);
  const previous = $derived(panels.find(({ address }) => address === trail.at(-1)));
  const scene = $derived(
    view?.scenes.findIndex(({ id }) => view?.scene && isSame(id, view.scene)) ?? -1,
  );

  follow((next) => {
    const { wanted } = next;
    if (wanted && wanted.number !== view?.wanted?.number) {
      if (current && current.address !== wanted.address) trail = [...trail, current.address];
      chosen = wanted.address;
    }
    view = next;
  });

  $effect(() => {
    document.documentElement.lang = view?.language ?? "en";
  });
  $effect(() => {
    const kept = opened.filter((one) => panels.some(({ address }) => address === one.address));
    if (current && !kept.some(({ address }) => address === current.address)) kept.push(current);
    const same = kept.length === opened.length && kept.every((one, i) => one === opened[i]);
    if (!same) opened = kept;
  });

  const isSame = (one: SceneId, other: SceneId) =>
    one.plugin === other.plugin && one.page === other.page && one.variant === other.variant;

  /** In the user's language, or else in English. */
  const inLanguage = (text: MenuPanel["title"]) =>
    typeof text === "string" ? text : (text[view?.language ?? "en"] ?? text.en ?? "");

  function open(address: string) {
    trail = [];
    chosen = address;
  }
  function back() {
    chosen = trail.at(-1) ?? null;
    trail = trail.slice(0, -1);
  }

  const tools = $derived(
    shown.map(({ title, address }) => ({
      key: address,
      text: inLanguage(title),
      current: address === current?.address,
      open: () => open(address),
    })),
  );
</script>

{#if view}
  <div class="menu">
    <nav class="top">
      <div class="brand"><Logo /><span>BakingCore</span></div>
      <Tools {tools} label={t.nav.panels} more={t.nav.more} />
      <button class="button main" onclick={() => window.close()}>
        {t.inGame.done}<kbd>{t.menu.escape}</kbd>
      </button>
    </nav>
    <main>
      {#if view.scenes.length > 0}
        <aside>
          <label class="soft" for="scene">{t.menu.overlay}</label>
          <select
            id="scene"
            value={scene}
            onchange={(event) =>
              ask({
                type: "choose",
                scene: view?.scenes[Number(event.currentTarget.value)]?.id ?? null,
              })}
          >
            <option value={-1}>{t.menu.none}</option>
            {#each view.scenes as { title }, index (index)}
              <option value={index}>{inLanguage(title)}</option>
            {/each}
          </select>
          <button class="button" disabled={scene < 0} onclick={() => ask({ type: "edit" })}>
            {t.menu.edit}
          </button>
        </aside>
      {/if}
      <div class="panels">
        {#if previous}
          <div class="back-bar">
            <button class="button quiet" title={t.nav.back} onclick={back}>
              <Icon name="back" size={14} />{inLanguage(previous.title)}
            </button>
          </div>
        {/if}
        {#each opened as { title, address } (address)}
          <iframe
            src={address}
            title={inLanguage(title)}
            hidden={address !== current?.address}
            sandbox="allow-scripts allow-same-origin allow-forms allow-popups allow-modals"
          ></iframe>
        {:else}
          <p class="empty soft">{t.menu.empty}</p>
        {/each}
      </div>
    </main>
  </div>
  <p class="goes-on">{t.menu.goesOn}</p>
{/if}

<style>
  /* The game shows through, darker. */
  :global(:root[data-theme="dark"]) {
    background: transparent;
  }

  :global(#app) {
    display: grid;
    grid-template-rows: minmax(0, 720px) auto;
    align-content: center;
    justify-items: center;
    gap: 12px;
    padding: 24px;
    background: rgb(11 9 8 / 60%);
  }

  .menu {
    display: flex;
    flex-direction: column;
    width: min(1060px, 100%);
    overflow: hidden;
    background: var(--ground);
  }

  nav .button {
    flex: none;
    align-self: center;
    margin: 0 7px;
  }

  main {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  aside {
    --button: var(--ground);
    display: flex;
    flex: 0 0 190px;
    flex-direction: column;
    gap: 6px;
    padding: 14px 16px;
    background: var(--surface);
  }

  label {
    font-size: 12.5px;
  }

  kbd {
    font: inherit;
    opacity: 0.75;
  }

  .panels {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  /* A page that chooses no colour expects black on white. */
  iframe {
    flex: 1;
    width: 100%;
    min-height: 0;
    border: 0;
    background: white;
  }

  iframe[hidden] {
    display: none;
  }

  .empty {
    padding: 24px;
  }

  .goes-on {
    text-shadow: 0 1px 3px black;
  }
</style>
