import type { GameEvent, GameState, SourceInfo } from "../../../sdk/typescript/src/rl.ts";
import { api, onNews, toProblem } from "./api";
import { en, type Texts } from "./i18n/en";
import { fr } from "./i18n/fr";
import type {
  CatalogView,
  Entry,
  InGame,
  Installation,
  NearbyPc,
  News,
  Overview,
  PageView,
  Pcs,
  PluginDetails,
  PluginView,
  Problem,
  Settings,
  Simulation,
  UpdateView,
} from "./types";

export type View =
  | { name: "match" | "plugins" | "catalog" | "overlays" | "pcs" | "journal" | "settings" }
  | { name: "plugin"; plugin: string }
  | { name: "panel"; plugin: string; page: string; edit?: SceneToEdit };

/** The scene that a panel should open. */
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
const KEPT_EVENTS = 40;
const KEPT_ENTRIES = 1000;
const NOTICE_TIME = 5000;

/** Everything the interface knows, and what it can do. */
class App {
  ready = $state(false);
  view = $state<View>({ name: "match" });
  notice = $state<Notice | null>(null);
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
    inGame: { scene: null, shortcut: "" },
  });
  inGame = $state.raw<InGame>({ place: "off", editing: false, shortcut: true, reason: null });
  // Replaced as a whole ten times per second, so it need not be observed deeply.
  game = $state.raw<GameState>({ connection: "searching", match: null });
  sources = $state.raw<SourceInfo[]>([]);
  pcs = $state.raw<Pcs | null>(null);
  nearby = $state.raw<NearbyPc[]>([]);
  simulation = $state<Simulation | null>(null);
  scenarios = $state<string[]>([]);
  plugins = $state.raw<PluginView[]>([]);
  catalog = $state.raw<CatalogView>({ open: false, offers: null });
  journal = $state.raw<Entry[]>([]);
  update = $state.raw<UpdateView>({ type: "unsupported" });
  feed = $state.raw<FeedItem[]>([]);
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

  /** The game shown, unless it is the one of this PC. */
  readonly otherPc = $derived(
    this.sources.find((source) => source.active && source.id !== LOCAL) ?? null,
  );

  readonly panels = $derived(this.#pages("panel"));
  readonly scenes = $derived(this.plugins.filter(isActive).flatMap(scenesOf));
  /** The scenes that wait for the user to make something of them. */
  readonly emptyScenes = $derived(
    this.#pages("scene").filter(({ page }) => page.onlyVariants && page.variants.length === 0),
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

  open(view: View) {
    this.view = view;
  }

  plugin(id: string): PluginView | undefined {
    return this.plugins.find((plugin) => plugin.details.id === id);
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
      this.feed = [];
    }
  }

  async stopSimulation() {
    if (await this.attempt(() => api.stopSimulation())) {
      this.simulation = null;
      this.feed = [];
    }
  }

  async changeGame(action: () => Promise<Installation[]>): Promise<boolean> {
    return this.attempt(async () => {
      this.installations = await action();
    });
  }

  #show(overview: Overview) {
    this.version = overview.version;
    this.system = overview.system;
    this.problem = overview.problem;
    this.settings = overview.settings;
    this.game = overview.game;
    this.sources = overview.sources;
    this.pcs = overview.pcs;
    this.inGame = overview.inGame;
    this.simulation = overview.simulation;
    this.scenarios = overview.scenarios;
    this.plugins = overview.plugins;
    this.catalog = overview.catalog;
    this.journal = overview.journal;
    this.update = overview.update;
  }

  #receive(news: News) {
    switch (news.type) {
      case "game":
        this.game = news.data;
        break;
      case "inGame":
        this.inGame = news.data;
        break;
      case "plugins":
        this.plugins = news.data;
        break;
      case "catalog":
        this.catalog = news.data;
        break;
      case "sources": {
        const before = this.otherPc?.id;
        this.sources = news.data;
        // What happened belongs to the match of the other PC.
        if (this.otherPc?.id !== before) this.feed = [];
        break;
      }
      case "pcs":
        this.pcs = news.data;
        break;
      case "nearby":
        this.nearby = news.data;
        break;
      case "event":
        this.feed = [{ number: ++this.#events, event: news.data }, ...this.feed].slice(
          0,
          KEPT_EVENTS,
        );
        break;
      case "update":
        this.update = news.data;
        break;
      case "downloaded":
        this.say(news.data ? this.t.panel.downloaded : this.t.panel.notDownloaded);
        break;
      case "journal": {
        const last = this.journal.at(-1)?.number ?? 0;
        const added = news.data.filter((entry) => entry.number > last);
        this.journal = [...this.journal, ...added].slice(-KEPT_ENTRIES);
        break;
      }
    }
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

export function isActive(plugin: PluginView): boolean {
  return !["disabled", "missing", "conflict", "wrongSystem"].includes(plugin.status.type);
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
      };
      if (page.variants.length === 0) return page.onlyVariants ? [] : [scene];
      return page.variants.map(({ id, title }) => ({
        ...scene,
        key: `${key}/${id}`,
        variant: id,
        title,
      }));
    });
}

export const app = new App();
