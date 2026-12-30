<script lang="ts">
  import Logo from "../components/Logo.svelte";
  import { en } from "../lib/i18n/en";
  import { fr } from "../lib/i18n/fr";
  import type { MenuPanel, MenuView, SceneId } from "../lib/types";
  import { ask, follow } from "./window";

  let view = $state.raw<MenuView | null>(null);
  let chosen = $state<string | null>(null);
  /** Panels stay open behind the others, and while the menu is closed. */
  let opened = $state.raw<MenuPanel[]>([]);

  const t = $derived(view?.language === "fr" ? fr : en);
  const panels = $derived(view?.panels ?? []);
  const current = $derived(panels.find(({ address }) => address === chosen) ?? panels[0]);
  const scene = $derived(
    view?.scenes.findIndex(({ id }) => view?.scene && isSame(id, view.scene)) ?? -1,
  );

  follow((next) => {
    const { wanted } = next;
    if (wanted && wanted.number !== view?.wanted?.number) chosen = wanted.address;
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
</script>

{#if view}
  <div class="menu">
    <nav class="side">
      <div class="brand"><Logo />BakingCore</div>
      <div class="tools">
        {#if panels.length > 0}<p class="soft">{t.nav.panels}</p>{/if}
        {#each panels as { title, address } (address)}
          <button
            class="link"
            aria-current={address === current?.address ? "page" : undefined}
            onclick={() => (chosen = address)}
          >
            <i class="initial" aria-hidden="true">{inLanguage(title)[0]}</i>
            <span>{inLanguage(title)}</span>
          </button>
        {/each}
      </div>
      {#if view.scenes.length > 0}
        <section class="overlay">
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
        </section>
      {/if}
    </nav>
    <main>
      <header>
        <h1>{current ? inLanguage(current.title) : ""}</h1>
        <button class="button main" onclick={() => window.close()}>
          {t.inGame.done}<kbd>{t.menu.escape}</kbd>
        </button>
      </header>
      <div class="panels">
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
    grid-template-rows: minmax(0, 860px) auto;
    align-content: center;
    justify-items: center;
    gap: 16px;
    padding: 24px;
    background: rgb(11 9 8 / 60%);
  }

  .menu {
    display: grid;
    grid-template-columns: auto 1fr;
    width: min(1260px, 100%);
    overflow: hidden;
    background: var(--ground);
  }

  nav {
    width: clamp(180px, 22vw, 260px);
  }

  .tools {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    padding: 16px 0;
    overflow-y: auto;
  }

  .tools p {
    padding: 0 20px 4px;
    font-size: 14px;
  }

  .overlay {
    display: grid;
    gap: 8px;
    padding: 16px 20px 20px;
    font-size: 15px;
  }

  .overlay select {
    min-width: 0;
  }

  main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: 76px;
    padding: 0 16px 0 24px;
  }

  h1 {
    overflow: hidden;
    font-size: 34px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  kbd {
    font: inherit;
    opacity: 0.75;
  }

  .panels {
    flex: 1;
    min-height: 0;
  }

  /* A page that chooses no colour expects black on white. */
  iframe {
    display: block;
    width: 100%;
    height: 100%;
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
