//! Keeps the types of the interface equal to those of Rust.
//!
//! After changing the types, write the file again with:
//! `UPDATE=1 cargo test -p bakingcore-app`

use std::{env, fs, path::Path};

use bakingcore_host::presentation::{Readme, TextBlock, TextSpan};
use ts_rs::{Config, TS};

use crate::{
    game::Installation,
    in_game::{
        InGame, InGameSettings, MenuPanel, MenuScene, MenuView, Place, SceneId, WantedPanel,
    },
    journal::{Entry, EntryLevel},
    pcs::*,
    problem::{Code, Problem},
    settings::{Language, Settings, Theme},
    update::UpdateView,
    view::*,
};

macro_rules! declare {
    ($config:expr, $($type:ty),* $(,)?) => {
        [$( format!(
            "{}export {}\n",
            <$type>::docs().unwrap_or_default(),
            <$type>::decl($config),
        ) ),*].join("\n")
    };
}

#[test]
fn the_interface_has_the_same_types() {
    let config = Config::new().with_large_int("number");
    let types = declare!(
        &config,
        Overview,
        News,
        GameView,
        EventView,
        Simulation,
        PluginDetails,
        Access,
        UseView,
        PageView,
        PageKindView,
        VariantView,
        LinkView,
        PluginView,
        ShortcutView,
        CatalogView,
        AccountsView,
        AccountView,
        AccountProposalView,
        OfferView,
        Readme,
        TextBlock,
        TextSpan,
        PlanView,
        StepView,
        ChosenView,
        StatusView,
        Entry,
        EntryLevel,
        Installation,
        Pcs,
        SuggestedPcView,
        Reach,
        NetworkView,
        PairingCode,
        Pc,
        Allowed,
        PcStatus,
        NearbyPc,
        UpdateView,
        InGame,
        Place,
        InGameSettings,
        MenuView,
        MenuPanel,
        MenuScene,
        SceneId,
        WantedPanel,
        PanelId,
        Settings,
        Language,
        Theme,
        Problem,
        Code,
    );
    let text = format!(
        "// Written by src-tauri/src/types.rs. Do not edit.\n\n\
         import type {{ GameEvent, GameState, SourceInfo }} from \"../../../sdk/typescript/src/rl.ts\";\n\n\
         {types}"
    );

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/types.ts");
    if env::var_os("UPDATE").is_some() {
        fs::write(&path, &text).unwrap();
    }
    let current = fs::read_to_string(&path).unwrap_or_default();
    assert!(
        current.replace("\r\n", "\n") == text,
        "app/src/lib/types.ts is out of date, see src-tauri/src/types.rs"
    );
}
