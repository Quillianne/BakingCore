import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  Allowed,
  ChosenView,
  Installation,
  LinkView,
  News,
  Overview,
  PlanView,
  Problem,
  Readme,
  SceneId,
  Reach,
  Settings,
  Simulation,
  UpdateView,
} from "./types";

/** The commands of `src-tauri/src/commands.rs`. They throw a `Problem`. */
export const api = {
  overview: () => invoke<Overview>("overview"),
  startAgain: () => invoke<Overview>("start_again"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  labelTray: (language: string, show: string, quit: string) =>
    invoke<void>("label_tray", { language, show, quit }),
  copyText: (text: string) => invoke<void>("copy_text", { text }),
  openPage: (page: "home" | "writePlugins" | "issues" | "releases") => invoke<void>("open_page", { page }),

  setPluginEnabled: (plugin: string, enabled: boolean) =>
    invoke<void>("set_plugin_enabled", { plugin, enabled }),
  reloadPlugin: (plugin: string) => invoke<void>("reload_plugin", { plugin }),
  uninstallPlugin: (plugin: string) => invoke<void>("uninstall_plugin", { plugin }),
  openPluginFolder: (plugin: string) => invoke<void>("open_plugin_folder", { plugin }),
  choosePluginFolder: (title: string) =>
    invoke<ChosenView | null>("choose_plugin_folder", { title }),
  choosePluginFile: (title: string) => invoke<ChosenView | null>("choose_plugin_file", { title }),
  planPlugin: (plugin: string) => invoke<PlanView>("plan_plugin", { plugin }),
  /** Installs what one of the three commands above has just described. */
  installPlugin: (plugin: string) => invoke<void>("install_plugin", { plugin }),
  /** Returns whether there was something new. */
  refreshCatalog: () => invoke<boolean>("refresh_catalog"),
  /** What the author wrote about a plugin of the catalogue. */
  pluginReadme: (plugin: string) => invoke<Readme | null>("plugin_readme", { plugin }),
  /** The picture of a plugin of the catalogue, as a `data:` address. */
  pluginCover: (plugin: string) => invoke<string | null>("plugin_cover", { plugin }),
  openLink: (address: string) => invoke<void>("open_link", { address }),
  /** Answers what this plugin asked. */
  answerAccount: (plugin: string, yes: boolean) => invoke<void>("answer_account", { plugin, yes }),
  decideAccount: (id: string, mine: boolean) => invoke<void>("decide_account", { id, mine }),
  openSource: (plugin: string) => invoke<void>("open_source", { plugin }),
  panelUrl: (plugin: string, page: string) => invoke<string>("panel_url", { plugin, page }),
  sceneUrl: (plugin: string, page: string, variant: string | null) =>
    invoke<string>("scene_url", { plugin, page, variant }),
  renewSceneUrl: (plugin: string, page: string, variant: string | null) =>
    invoke<string>("renew_scene_url", { plugin, page, variant }),
  removeScene: (plugin: string, page: string, variant: string) =>
    invoke<void>("remove_scene", { plugin, page, variant }),
  addLink: (scene: SceneId, link: LinkView) => invoke<void>("add_link", { scene, link }),
  /** Without an `id`, this is the main link of the scene. */
  changeLink: (scene: SceneId, link: LinkView) => invoke<void>("change_link", { scene, link }),
  removeLink: (plugin: string, id: number) => invoke<void>("remove_link", { plugin, id }),
  linkUrl: (plugin: string, id: number) => invoke<string>("link_url", { plugin, id }),
  renewLinkUrl: (plugin: string, id: number) => invoke<string>("renew_link_url", { plugin, id }),

  gameInstallations: () => invoke<Installation[]>("game_installations"),
  chooseGameFolder: (title: string) => invoke<Installation[]>("choose_game_folder", { title }),
  enableGameApi: (folder: string) => invoke<Installation[]>("enable_game_api", { folder }),
  restoreGameFile: (folder: string) => invoke<Installation[]>("restore_game_file", { folder }),

  showInGame: (scene: SceneId | null) => invoke<void>("show_in_game", { scene }),
  /** The main game without a `source`. */
  followInGame: (source: string | null) => invoke<void>("follow_in_game", { source }),
  setInGameShortcut: (shortcut: string) => invoke<void>("set_in_game_shortcut", { shortcut }),
  setPluginShortcut: (plugin: string, shortcut: string, keys: string | null) =>
    invoke<void>("set_plugin_shortcut", { plugin, shortcut, keys }),
  editInGame: (on: boolean) => invoke<void>("edit_in_game", { on }),
  openInGameMenu: (on: boolean) => invoke<void>("open_in_game_menu", { on }),

  startSimulation: (simulation: Simulation) => invoke<void>("start_simulation", { simulation }),
  stopSimulation: () => invoke<void>("stop_simulation"),

  setActiveGame: (source: string) => invoke<void>("set_active_game", { source }),
  nameThisPc: (name: string) => invoke<void>("name_this_pc", { name }),
  /** Shows a code for a new PC. */
  acceptPc: (reach: Reach, allowed: Allowed) => invoke<void>("accept_pc", { reach, allowed }),
  reachFrom: (reach: Reach) => invoke<void>("reach_from", { reach }),
  pausePcs: (paused: boolean) => invoke<void>("pause_pcs", { paused }),
  hideCode: () => invoke<void>("hide_code"),
  linkPc: (address: string, code: string, allowed: Allowed) =>
    invoke<void>("link_pc", { address, code, allowed }),
  allowPc: (pc: string, allowed: Allowed) => invoke<void>("allow_pc", { pc, allowed }),
  allowPlugin: (pc: string, plugin: string, allowed: boolean) =>
    invoke<void>("allow_plugin", { pc, plugin, allowed }),
  renamePc: (pc: string, name: string) => invoke<void>("rename_pc", { pc, name }),
  movePc: (pc: string, address: string | null) => invoke<void>("move_pc", { pc, address }),
  forgetPc: (pc: string) => invoke<void>("forget_pc", { pc }),
  searchPcs: (active: boolean) => invoke<void>("search_pcs", { active }),

  checkUpdate: () => invoke<UpdateView>("check_update"),
  /** Closes the app, then opens the new version. */
  installUpdate: () => invoke<void>("install_update"),
};

export function onNews(action: (news: News) => void) {
  return listen<News>("news", (event) => action(event.payload));
}

/** Whatever was thrown, as something that can be shown. */
export function toProblem(error: unknown): Problem {
  if (typeof error === "object" && error !== null && "code" in error && "detail" in error) {
    return error as Problem;
  }
  return { code: "other", detail: String(error) };
}
