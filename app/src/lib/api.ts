import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  Installation,
  News,
  Overview,
  PluginDetails,
  Problem,
  Settings,
  Simulation,
} from "./types";

/** The commands of `src-tauri/src/commands.rs`. They throw a `Problem`. */
export const api = {
  overview: () => invoke<Overview>("overview"),
  startAgain: () => invoke<Overview>("start_again"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  labelTray: (show: string, quit: string) => invoke<void>("label_tray", { show, quit }),
  copyText: (text: string) => invoke<void>("copy_text", { text }),
  openPage: (page: "home" | "writePlugins" | "issues") => invoke<void>("open_page", { page }),

  setPluginEnabled: (plugin: string, enabled: boolean) =>
    invoke<void>("set_plugin_enabled", { plugin, enabled }),
  reloadPlugin: (plugin: string) => invoke<void>("reload_plugin", { plugin }),
  uninstallPlugin: (plugin: string) => invoke<void>("uninstall_plugin", { plugin }),
  openPluginFolder: (plugin: string) => invoke<void>("open_plugin_folder", { plugin }),
  choosePlugin: (title: string) => invoke<PluginDetails | null>("choose_plugin", { title }),
  installChosenPlugin: (plugin: string) => invoke<void>("install_chosen_plugin", { plugin }),
  panelUrl: (plugin: string, page: string) => invoke<string>("panel_url", { plugin, page }),
  sceneUrl: (plugin: string, page: string, variant: string | null) =>
    invoke<string>("scene_url", { plugin, page, variant }),
  renewSceneUrl: (plugin: string, page: string, variant: string | null) =>
    invoke<string>("renew_scene_url", { plugin, page, variant }),

  gameInstallations: () => invoke<Installation[]>("game_installations"),
  chooseGameFolder: (title: string) => invoke<Installation[]>("choose_game_folder", { title }),
  enableGameApi: (folder: string) => invoke<Installation[]>("enable_game_api", { folder }),
  restoreGameFile: (folder: string) => invoke<Installation[]>("restore_game_file", { folder }),

  startSimulation: (simulation: Simulation) => invoke<void>("start_simulation", { simulation }),
  stopSimulation: () => invoke<void>("stop_simulation"),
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
