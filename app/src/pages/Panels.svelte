<script lang="ts">
  import Empty from "../components/Empty.svelte";
  import Icon from "../components/Icon.svelte";
  import { api } from "../lib/api";
  import { app, type Text, type View } from "../lib/app.svelte";

  type PanelView = Extract<View, { name: "panel" }>;

  interface Opened {
    key: string;
    title: Text;
    url: Promise<string>;
  }

  /** Panels stay open behind the others, so that no work is lost. */
  let opened = $state.raw<Opened[]>([]);
  /** The last view that asked for a scene, or for a new one, so that it is opened only once. */
  let answered: View | undefined;

  const wanted = $derived(app.view.name === "panel" ? app.view : null);
  const current = $derived(wanted && `${wanted.plugin}/${wanted.page}`);
  const available = $derived(
    new Map(app.panels.map((panel) => [`${panel.plugin.details.id}/${panel.page.name}`, panel])),
  );

  /**
   * Tells the page which language the user chose, and which scene to edit
   * or to make. The theme follows by itself.
   */
  async function address({ plugin, page, edit, create }: PanelView): Promise<string> {
    const url = new URL(await api.panelUrl(plugin, page));
    url.searchParams.set("language", app.locale);
    if (edit) {
      url.searchParams.set("edit", edit.page);
      if (edit.variant !== null) url.searchParams.set("variant", edit.variant);
    }
    if (create) url.searchParams.set("create", create);
    return url.href;
  }

  $effect(() => {
    let kept = opened.filter(({ key }) => available.has(key));
    const panel = current ? available.get(current) : undefined;
    const asks = wanted !== answered && Boolean(wanted?.edit || wanted?.create);
    // The page only reads its address when it loads.
    if (panel && asks) kept = kept.filter(({ key }) => key !== current);
    if (wanted && current && panel && !kept.some(({ key }) => key === current)) {
      answered = wanted;
      const url = address(asks ? wanted : { ...wanted, edit: undefined, create: undefined });
      kept.push({ key: current, title: panel.page.title, url });
    }
    const same = kept.length === opened.length && kept.every((one, i) => one === opened[i]);
    if (!same) opened = kept;
  });
</script>

<div class="panels" hidden={!wanted}>
  {#if app.inEditor}
    <div class="bar">
      <button class="button quiet" onclick={() => app.open({ name: "overlays" })}>
        <Icon name="back" size={14} />{app.t.nav.overlays}
      </button>
    </div>
  {/if}
  {#each opened as { key, title, url } (key)}
    {#await url then src}
      <!--
        Comes from the local server, so it is a foreign page for the app: Tauri
        gives it no command, and it cannot replace the page around it.
      -->
      <iframe
        {src}
        title={app.inLanguage(title)}
        hidden={key !== current}
        sandbox="allow-scripts allow-same-origin allow-forms allow-popups allow-modals allow-downloads"
        allow="clipboard-write; fullscreen"
      ></iframe>
    {:catch}
      <div class="missing" hidden={key !== current}>
        <Empty title={app.t.panel.unavailable} text={app.t.panel.unavailableText} />
      </div>
    {/await}
  {/each}
  {#if wanted && current && !available.has(current)}
    <div class="missing">
      <Empty title={app.t.panel.unavailable} text={app.t.panel.unavailableText}>
        <button
          class="button"
          onclick={() => app.open({ name: "plugin", plugin: wanted.plugin })}
        >
          {app.t.panel.seePlugin}
        </button>
      </Empty>
    </div>
  {/if}
</div>

<style>
  .panels:not([hidden]) {
    display: flex;
    flex-direction: column;
    height: 100%;
  }

  .bar {
    flex: none;
    padding: 3px 8px;
    border-bottom: 1px solid var(--line);
  }

  .bar .button {
    min-height: 30px;
    padding: 0 10px 0 6px;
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

  .missing {
    padding: 20px var(--side-gap);
  }
</style>
