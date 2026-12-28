/// Every command must be listed here and allowed in `capabilities/main.json`.
/// Tauri then refuses them to any page that is not our own.
const COMMANDS: &[&str] = &[
    "overview",
    "start_again",
    "save_settings",
    "label_tray",
    "copy_text",
    "open_page",
    "set_plugin_enabled",
    "reload_plugin",
    "uninstall_plugin",
    "open_plugin_folder",
    "choose_plugin",
    "install_chosen_plugin",
    "panel_url",
    "scene_url",
    "renew_scene_url",
    "game_installations",
    "choose_game_folder",
    "enable_game_api",
    "restore_game_file",
    "start_simulation",
    "stop_simulation",
];

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    if let Err(error) = tauri_build::try_build(attributes) {
        panic!("{error:#}");
    }
}
