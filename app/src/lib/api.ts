import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  Allowed,
  ChosenView,
  Installation,
  News,
  Overview,
  PlanView,
  Problem,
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
  refreshCatalog: () => invoke<void>("refresh_catalog"),
  openSource: (plugin: string) => invoke<void>("open_source", { plugin }),
  panelUrl: (plugin: string, page: string) => invoke<string>("panel_url", { plugin, page }),
  sceneUrl: (plugin: string, page: string, variant: string | null) =>
    invoke<string>("scene_url", { plugin, page, variant }),
  renewSceneUrl: (plugin: string, page: string, variant: string | null) =>
    invoke<string>("renew_scene_url", { plugin, page, variant }),

  gameInstallations: () => invoke<Installation[]>("game_installations"),
  chooseGameFolder: (title: string) => invoke<Installation[]>("choose_game_folder", { title }),
  enableGameApi: (folder: string) => invoke<Installation[]>("enable_game_api", { folder }),
  restoreGameFile: (folder: string) => invoke<Installation[]>("restore_game_file", { folder }),

  showInGame: (scene: SceneId | null) => invoke<void>("show_in_game", { scene }),
  setInGameShortcut: (shortcut: string) => invoke<void>("set_in_game_shortcut", { shortcut }),
  setPluginShortcut: (plugin: string, shortcut: string, keys: string | null) =>
    invoke<void>("set_plugin_shortcut", { plugin, shortcut, keys }),
  editInGame: (on: boolean) => invoke<void>("edit_in_game", { on }),

  startSimulation: (simulation: Simulation) => invoke<void>("start_simulation", { simulation }),
  stopSimulation: () => invoke<void>("stop_simulation"),

  setActiveGame: (source: string) => invoke<void>("set_active_game", { source }),
  nameThisPc: (name: string) => invoke<void>("name_this_pc", { name }),
  openToPcs: (reach: Reach | null) => invoke<void>("open_to_pcs", { reach }),
  showCode: (allowed: Allowed) => invoke<void>("show_code", { allowed }),
  hideCode: () => invoke<void>("hide_code"),
  linkPc: (address: string, code: string, allowed: Allowed) =>
    invoke<void>("link_pc", { address, code, allowed }),
  allowPc: (pc: string, allowed: Allowed) => invoke<void>("allow_pc", { pc, allowed }),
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
