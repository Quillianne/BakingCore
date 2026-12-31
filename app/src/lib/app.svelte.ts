import type { GameEvent, GameState, SourceInfo } from "../../../sdk/typescript/src/rl.ts";
import { api, onNews, toProblem } from "./api";
import { en, type Texts } from "./i18n/en";
import { fr } from "./i18n/fr";
import type {
  AccountsView,
  AccountView,
  CatalogView,
  Entry,
  InGame,
  Installation,
  LinkView,
  NearbyPc,
  News,
  Overview,
  PageView,
  Pcs,
  PluginDetails,
  PluginView,
  OfferView,
  Problem,
  Settings,
  Simulation,
  UpdateView,
} from "./types";

export type View =
  | { name: "match" | "plugins" | "catalog" | "overlays" | "pcs" | "journal" }
  /** One part of the settings: of the app, or the page of a plugin as in `toolKey`. */
  | { name: "settings"; part?: string }
  | { name: "plugin"; plugin: string }
  /** A plugin of the catalogue, installed or not. */
  | { name: "offer"; plugin: string }
  | { name: "panel"; plugin: string; page: string; edit?: SceneToEdit; create?: string };

/** The scene that a panel should open. A view has `create` instead for a new one: the page it is made with. */
export interface SceneToEdit {
  page: string;
  variant: string | null;
}

/** What a plugin wrote: one text, or one per language. */
export type Text = PageView["title"];

export interface PageOfPlugin {
  plugin: PluginView;
  page: PageView;
}

/** What can be shown in OBS: a page, or one of the scenes the user made with it. */
export interface Scene {
  key: string;
  plugin: PluginView;
  page: string;
  variant: string | null;
  title: Text;
  /** The panel of the same plugin that edits it, if there is one. */
  editor: string | null;
  /** The user can delete it from here. */
  removable: boolean;
  /** The main link, then those that the user added. */
  links: LinkView[];
}

export interface FeedItem {
  number: number;
  event: GameEvent;
}

interface Notice {
  text: string;
  problem: Problem | null;
}

/** The name of the game of this PC in the core. */
export const LOCAL = "local";
/** The contract of the app that gives plugins the accounts of the user. */
export const ACCOUNTS = "baking.accounts";
const NO_GAME: GameState = { connection: "searching", match: null };
/** How many there are in `app.css`. */
const PC_COLORS = 6;
/** As the game and its replays write them. */
const PLATFORMS: Record<string, string> = {
  epic: "Epic Games",
  steam: "Steam",
  ps4: "PlayStation",
  dingo: "Xbox",
  xboxone: "Xbox",
  switch: "Nintendo Switch",
  nnx: "Nintendo Switch",
};
const KEPT_EVENTS = 40;
const KEPT_ENTRIES = 1000;
const NOTICE_TIME = 5000;

/** Everything the interface knows, and what it can do. */
class App {
  ready = $state(false);
  view = $state<View>({ name: "match" });
  /** The pages that led to this one, if the user did not choose it in the menu. */
  #trail = $state.raw<View[]>([]);
  notice = $state<Notice | null>(null);
  /** Grows when an address is replaced, for the pictures that were opened with it. */
  renewals = $state(0);
  /** An open dialog covers the page, so it shows the notices itself. */
  inDialog = $state(false);

  version = $state("");
  system = $state("");
  problem = $state<Problem | null>(null);
  settings = $state<Settings>({
    language: "system",
    theme: "system",
    keepRunning: true,
    gameFolder: null,
    mainGame: null,
    toolOrder: [],
    inGame: { scene: null, source: LOCAL, shortcut: "" },
  });
  inGame = $state.raw<InGame>({
    place: "off",
    editing: false,
    menu: false,
    shortcut: true,
    reason: null,
  });
  /** Each is replaced as a whole ten times per second. */
  games = $state.raw<Record<string, GameState>>({});
  feeds = $state.raw<Record<string, FeedItem[]>>({});
  /** The game that the user looks at here, if it is not the main one. */
  viewing = $state<string | null>(null);
  #sources = $state.raw<SourceInfo[]>([]);
  pcs = $state.raw<Pcs | null>(null);
  nearby = $state.raw<NearbyPc[]>([]);
  simulation = $state<Simulation | null>(null);
  scenarios = $state<string[]>([]);
  plugins = $state.raw<PluginView[]>([]);
  catalog = $state.raw<CatalogView>({ open: false, offers: null });
  accounts = $state.raw<AccountsView>({ mine: [], removed: [], proposed: [] });
  journal = $state.raw<Entry[]>([]);
  update = $state.raw<UpdateView>({ type: "unsupported" });
  installations = $state.raw<Installation[] | null>(null);

  readonly locale = $derived.by(() => {
    if (this.settings.language !== "system") {
      return this.settings.language === "french" ? "fr" : "en";
    }
    return navigator.language.toLowerCase().startsWith("fr") ? "fr" : "en";
  });
  readonly t: Texts = $derived(this.locale === "fr" ? fr : en);

  /** A text of a plugin in the user's language, or else in English. */
  readonly inLanguage = (text: Text): string =>
    typeof text === "string" ? text : (text[this.locale] ?? text.en ?? "");

  /** This PC first, then the others as they were linked. */
  readonly sources: SourceInfo[] = $derived.by(() => {
    const linked = this.pcs?.linked.map(({ source }) => source) ?? [];
    const rank = ({ id }: SourceInfo) => (id === LOCAL ? -1 : linked.indexOf(id));
    return [...this.#sources].sort((a, b) => rank(a) - rank(b));
  });
  /** The game that plugins and links follow by default. */
  readonly main = $derived(this.sources.find((source) => source.active)?.id ?? LOCAL);
  /** The game shown on the page of the match. */
  readonly viewed = $derived(
    this.sources.some(({ id }) => id === this.viewing) ? (this.viewing as string) : this.main,
  );
  readonly game = $derived(this.stateOf(this.viewed));
  readonly feed = $derived(this.feeds[this.viewed] ?? []);
  /** There is more than the game of this PC, so say which one is shown. */
  readonly hasOtherPcs = $derived(this.sources.some(({ id }) => id !== LOCAL));

  readonly panels = $derived(this.#pages("panel"));
  /** The plugins that have settings, called and ordered as their tools in the menu. */
  readonly pluginSettings = $derived.by(() => {
    const plugins = this.tools.map(({ plugin }) => plugin.details.id);
    const place = ({ plugin }: PageOfPlugin) => {
      const index = plugins.indexOf(plugin.details.id);
      return index < 0 ? plugins.length : index;
    };
    return this.#pages("settings").sort((one, other) => place(one) - place(other));
  });
  /** Those of the menu. The page of the overlays leads to the others. */
  readonly tools = $derived.by(() => {
    const order = this.settings.toolOrder;
    // Those that have no place yet come last, in the order of the plugins.
    const place = (tool: PageOfPlugin) => {
      const index = order.indexOf(toolKey(tool));
      return index < 0 ? order.length : index;
    };
    const tools = this.panels.filter((panel) => !isOnlyEditor(panel));
    return tools.sort((one, other) => place(one) - place(other));
  });
  /** An editor is a part of the overlays, since the menu does not have it. */
  readonly inEditor = $derived.by(() => {
    const { view } = this;
    if (view.name !== "panel") return false;
    const panel = this.panels.find(
      ({ plugin, page }) => plugin.details.id === view.plugin && page.name === view.page,
    );
    return panel !== undefined && isOnlyEditor(panel);
  });
  readonly scenes = $derived(this.plugins.filter(isActive).flatMap(scenesOf));
  /** The scenes that wait for the user to make something of them. */
  readonly emptyScenes = $derived(
    this.#pages("scene").filter(({ page }) => page.onlyVariants && page.variants.length === 0),
  );
  /** The pages with which the user can make another scene. */
  readonly makers = $derived(
    this.#pages("scene").filter(
      ({ page }) => page.onlyVariants && page.editor !== null && page.variants.length > 0,
    ),
  );
  /** The scene shown above the game, if it can be. */
  readonly sceneInGame = $derived.by(() => {
    const id = this.settings.inGame.scene;
    return this.scenes.find(
      ({ plugin, page, variant }) =>
        plugin.details.id === id?.plugin && page === id.page && variant === id.variant,
    );
  });

  #noticeTimer: ReturnType<typeof setTimeout> | undefined;
  #events = 0;
  /** The last change of the settings to be saved. */
  #saving: Promise<unknown> = Promise.resolve();

  async start() {
    // Listens first, so that nothing is missed in between.
    await onNews((news) => this.#receive(news));
    this.#show(await api.overview());
    this.ready = true;
    this.installations = await api.gameInstallations();
  }

  async startAgain() {
    this.#show(await api.startAgain());
  }

  /** Opens a page from the menu, or from the page that it belongs to. */
  open(view: View) {
    this.#trail = [];
    this.view = view;
  }

  /** Opens a page from another one, to which the user can go back. */
  follow(view: View) {
    if (!isSameView(view, this.view)) this.#trail = [...this.#trail, this.view];
    this.view = view;
  }

  /** Where to go back to, if there is a better place than the menu. */
  readonly previous: View | null = $derived.by(() => {
    const last = this.#trail.at(-1);
    if (last) return last;
    if (this.view.name === "plugin") return { name: "plugins" };
    if (this.view.name === "offer") return { name: "catalog" };
    return this.inEditor ? { name: "overlays" } : null;
  });

  /** Shows another part of the settings, without leaving them. */
  turnTo(part: string) {
    this.view = { name: "settings", part };
  }

  back() {
    const { previous } = this;
    if (!previous) return;
    this.#trail = this.#trail.slice(0, -1);
    this.view = previous;
  }

  /** What to call a page, as the menu does. */
  viewName(view: View): string {
    switch (view.name) {
      case "panel": {
        const page = this.plugin(view.plugin)?.details.pages.find(({ name }) => name === view.page);
        return page ? this.inLanguage(page.title) : this.t.nav.plugins;
      }
      case "plugin":
        return this.plugin(view.plugin)?.details.name ?? this.t.nav.plugins;
      case "offer":
        return this.offer(view.plugin)?.details.name ?? this.t.plugins.catalog;
      case "catalog":
        return this.t.plugins.catalog;
      default:
        return this.t.nav[view.name];
    }
  }

  plugin(id: string): PluginView | undefined {
    return this.plugins.find((plugin) => plugin.details.id === id);
  }

  offer(id: string): OfferView | undefined {
    return this.catalog.offers?.find((offer) => offer.details.id === id);
  }

  stateOf(source: string): GameState {
    return this.games[source] ?? NO_GAME;
  }

  /** What to call the PC of a game. */
  pcName(source: string): string {
    if (source === LOCAL) return this.t.game.here;
    const name = this.sources.find(({ id }) => id === source)?.name;
    const linked = this.pcs?.linked.find((pc) => pc.source === source)?.name;
    return name || linked || this.t.game.unknownPc;
  }

  /** The same inside a sentence. */
  pcInText(source: string): string {
    return source === LOCAL ? this.t.game.hereInText : this.pcName(source);
  }

  /** The same colour everywhere for the same PC. */
  pcColor(source: string): string {
    if (source === LOCAL) return "var(--pc-here)";
    const index = this.pcs?.linked.findIndex((pc) => pc.source === source) ?? -1;
    return index < 0 ? "var(--soft)" : `var(--pc-${(index % PC_COLORS) + 1})`;
  }

  async setMain(source: string) {
    await this.attempt(() => api.setActiveGame(source));
  }

  /** Opens the page of the match on one of the PCs. */
  watch(source: string) {
    this.viewing = source;
    this.open({ name: "match" });
  }

  async followInGame(source: string | null) {
    if (await this.attempt(() => api.followInGame(source))) {
      this.settings.inGame.source = source;
    }
  }

  /** The player of this PC is in a match, so nothing should cover the app. */
  readonly isPlaying = $derived.by(() => {
    const { match } = this.stateOf(LOCAL);
    return match !== null && !match.savedReplay && !["ended", "podium"].includes(match.phase);
  });

  /** What to call an account whose name may not be known yet. */
  accountName({ id, name }: AccountView): string {
    return name ?? this.t.accounts.unnamed(id.split("|")[1]?.slice(-4) ?? "");
  }

  /** Where an account comes from. */
  platformName({ id }: AccountView): string {
    const platform = id.split("|")[0] ?? "";
    return PLATFORMS[platform.toLowerCase()] ?? platform;
  }

  /** The name of a team, in the user's language unless its players chose one. */
  teamName(number: number): string {
    const name = this.game.match?.teams.find((team) => team.number === number)?.name;
    const standard = number === 0 ? "Blue" : "Orange";
    if (name && name !== standard) return name;
    return number === 0 ? this.t.match.blue : this.t.match.orange;
  }

  say(text: string, problem: Problem | null = null) {
    clearTimeout(this.#noticeTimer);
    this.notice = { text, problem };
    // A problem stays until it is read.
    if (!problem) {
      this.#noticeTimer = setTimeout(() => (this.notice = null), NOTICE_TIME);
    }
  }

  dismiss() {
    clearTimeout(this.#noticeTimer);
    this.notice = null;
  }

  /** Runs an action and shows why it failed, if it does. */
  async attempt(action: () => Promise<unknown>): Promise<boolean> {
    try {
      await action();
      return true;
    } catch (error) {
      const problem = toProblem(error);
      this.say(this.t.problems[problem.code], problem);
      return false;
    }
  }

  async change(settings: Partial<Settings>) {
    // At once, so that the next change starts from this one.
    this.settings = { ...this.settings, ...settings };
    // One at a time, or an older change could be the last one applied.
    this.#saving = this.#saving.then(() =>
      this.attempt(() => api.saveSettings(this.settings)),
    );
    await this.#saving;
  }

  /** Swaps a tool with the one before or after it in the menu. */
  async moveTool(tool: PageOfPlugin, by: -1 | 1) {
    const keys = this.tools.map(toolKey);
    const key = toolKey(tool);
    const other = keys[keys.indexOf(key) + by];
    if (other === undefined) return;
    // Those of plugins that are off keep their place.
    const all = [...new Set([...this.settings.toolOrder, ...keys])];
    const toolOrder = all.map((one) => (one === key ? other : one === other ? key : one));
    await this.change({ toolOrder });
  }

  /** Shows a scene above the game, or nothing. */
  async showInGame(scene: Scene | null) {
    const id = scene && {
      plugin: scene.plugin.details.id,
      page: scene.page,
      variant: scene.variant,
    };
    if (await this.attempt(() => api.showInGame(id))) {
      this.settings.inGame.scene = id;
    }
  }

  async setInGameShortcut(shortcut: string) {
    if (await this.attempt(() => api.setInGameShortcut(shortcut))) {
      this.settings.inGame.shortcut = shortcut;
    }
  }

  /** Installs the plugin that the user was shown. */
  install({ id, name }: PluginDetails): Promise<boolean> {
    return this.attempt(async () => {
      await api.installPlugin(id);
      this.say(this.t.install.done(name));
    });
  }

  async simulate(simulation: Simulation) {
    if (await this.attempt(() => api.startSimulation(simulation))) {
      this.simulation = simulation;
      this.viewing = null;
      this.#forget(LOCAL);
    }
  }

  async stopSimulation() {
    if (await this.attempt(() => api.stopSimulation())) {
      this.simulation = null;
      this.#forget(LOCAL);
    }
  }

  async changeGame(action: () => Promise<Installation[]>): Promise<boolean> {
    return this.attempt(async () => {
      this.installations = await action();
    });
  }

  /** What happened belongs to a game that is gone. */
  #forget(source: string) {
    this.feeds = { ...this.feeds, [source]: [] };
  }

  #show(overview: Overview) {
    this.version = overview.version;
    this.system = overview.system;
    this.problem = overview.problem;
    this.settings = overview.settings;
    this.games = Object.fromEntries(overview.games.map(({ source, state }) => [source, state]));
    this.#sources = overview.sources;
    this.pcs = overview.pcs;
    this.inGame = overview.inGame;
    this.simulation = overview.simulation;
    this.scenarios = overview.scenarios;
    this.plugins = overview.plugins;
    this.catalog = overview.catalog;
    this.accounts = overview.accounts;
    this.journal = overview.journal;
    this.update = overview.update;
  }

  #receive(news: News) {
    switch (news.type) {
      case "game":
        this.games = { ...this.games, [news.data.source]: news.data.state };
        break;
      case "inGame":
        this.inGame = news.data;
        break;
      case "inGameSettings":
        this.settings.inGame = news.data;
        break;
      case "plugins":
        this.plugins = news.data;
        break;
      case "catalog":
        this.catalog = news.data;
        break;
      case "accounts":
        this.accounts = news.data;
        break;
      case "sources":
        this.#sources = news.data;
        break;
      case "pcs":
        this.pcs = news.data;
        break;
      case "nearby":
        this.nearby = news.data;
        break;
      case "event": {
        const { source, event } = news.data;
        const feed = [{ number: ++this.#events, event }, ...(this.feeds[source] ?? [])];
        this.feeds = { ...this.feeds, [source]: feed.slice(0, KEPT_EVENTS) };
        break;
      }
      case "update":
        this.update = news.data;
        break;
      case "installations":
        this.installations = news.data;
        break;
      case "downloaded":
        this.say(news.data ? this.t.panel.downloaded : this.t.panel.notDownloaded);
        break;
      case "linkFailed":
        this.say(this.t.panel.linkFailed);
        break;
      case "openPanel":
        this.#openPanel(news.data);
        break;
      case "journal": {
        const last = this.journal.at(-1)?.number ?? 0;
        const added = news.data.filter((entry) => entry.number > last);
        this.journal = [...this.journal, ...added].slice(-KEPT_ENTRIES);
        break;
      }
    }
  }

  /** Shows a page that a plugin wants to show. */
  #openPanel({ plugin, page }: { plugin: string; page: string }) {
    const isIt = (one: PageOfPlugin) => one.plugin.details.id === plugin && one.page.name === page;
    const settings = this.pluginSettings.find(isIt);
    this.follow(
      settings ? { name: "settings", part: toolKey(settings) } : { name: "panel", plugin, page },
    );
  }

  /** The pages of the plugins that can show them. */
  #pages(kind: PageView["kind"]): PageOfPlugin[] {
    return this.plugins
      .filter(isActive)
      .flatMap((plugin) =>
        plugin.details.pages.filter((page) => page.kind === kind).map((page) => ({ plugin, page })),
      );
  }
}

/** Whether two views are the same page, whatever it was asked to show. */
function isSameView(one: View, other: View): boolean {
  const { name, plugin, page } = { plugin: null, page: null, ...one };
  const same = { plugin: null, page: null, ...other };
  return name === same.name && plugin === same.plugin && page === same.page;
}

export function isActive(plugin: PluginView): boolean {
  return !["disabled", "missing", "conflict", "wrongSystem"].includes(plugin.status.type);
}

/** How the settings call a tool. */
export const toolKey = ({ plugin, page }: PageOfPlugin) => `${plugin.details.id}/${page.name}`;

/** Whether a panel does nothing but edit the scenes that the user makes. */
export function isOnlyEditor({ plugin, page }: PageOfPlugin): boolean {
  const edited = plugin.details.pages.filter(({ editor }) => editor === page.name);
  return edited.length > 0 && edited.every(({ onlyVariants }) => onlyVariants);
}

export function scenesOf(plugin: PluginView): Scene[] {
  return plugin.details.pages
    .filter((page) => page.kind === "scene")
    .flatMap((page) => {
      const key = `${plugin.details.id}/${page.name}`;
      const scene: Scene = {
        key,
        plugin,
        page: page.name,
        variant: null,
        title: page.title,
        editor: page.editor,
        removable: false,
        links: linksOf(page, null),
      };
      if (page.variants.length === 0) return page.onlyVariants ? [] : [scene];
      return page.variants.map(({ id, title }) => ({
        ...scene,
        key: `${key}/${id}`,
        variant: id,
        title,
        removable: page.removable,
        links: linksOf(page, id),
      }));
    });
}

function linksOf(page: PageView, variant: string | null): LinkView[] {
  const links = page.links.filter((link) => link.variant === variant);
  const main = links.find(({ id }) => id === null);
  return [
    main ?? { id: null, variant, name: "", source: null },
    ...links.filter(({ id }) => id !== null),
  ];
}

export const app = new App();
