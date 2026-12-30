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
    "choose_plugin_folder",
    "choose_plugin_file",
    "plan_plugin",
    "install_plugin",
    "refresh_catalog",
    "open_source",
    "panel_url",
    "scene_url",
    "renew_scene_url",
    "add_link",
    "change_link",
    "remove_link",
    "link_url",
    "renew_link_url",
    "game_installations",
    "choose_game_folder",
    "enable_game_api",
    "restore_game_file",
    "show_in_game",
    "follow_in_game",
    "set_in_game_shortcut",
    "set_plugin_shortcut",
    "edit_in_game",
    "open_in_game_menu",
    "start_simulation",
    "stop_simulation",
    "set_active_game",
    "name_this_pc",
    "accept_pc",
    "reach_from",
    "pause_pcs",
    "hide_code",
    "link_pc",
    "allow_pc",
    "rename_pc",
    "move_pc",
    "allow_plugin",
    "forget_pc",
    "search_pcs",
    "check_update",
    "install_update",
];

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    if let Err(error) = tauri_build::try_build(attributes) {
        panic!("{error:#}");
    }
}
