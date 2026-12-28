//! Keeps the types of the TypeScript SDK equal to those of Rust.
//!
//! After changing the types, write the file again with:
//! `UPDATE=1 cargo test -p bakingcore-api --features typescript`

use std::{env, fs, path::Path};

use bakingcore_api::{command::*, rl::*};
use ts_rs::{Config, TS};

macro_rules! declare {
    ($config:expr, $($type:ty),* $(,)?) => {
        [$( format!("{}export {}\n", docs::<$type>(), <$type>::decl($config)) ),*].join("\n")
    };
}

fn docs<T: TS>() -> String {
    T::docs().unwrap_or_default()
}

#[test]
fn the_sdk_has_the_same_types() {
    let config = Config::new().with_large_int("number");
    let types = declare!(
        &config,
        SourceId,
        SourceInfo,
        Connection,
        GameState,
        Match,
        Phase,
        Perspective,
        Clock,
        Team,
        Player,
        PlayerStats,
        Reading<Car>,
        Missing,
        Car,
        Ball,
        PlayerRef,
        SavedReplay,
        ReplayPosition,
        GameEvent,
        EventKind,
        LeaveReason,
        Goal,
        Vector3,
        Focus,
        CameraView,
        Command,
    );
    let text = format!("// Written by crates/api/tests/typescript.rs. Do not edit.\n\n{types}");

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sdk/typescript/src/rl.ts");
    if env::var_os("UPDATE").is_some() {
        fs::write(&path, &text).unwrap();
    }
    let current = fs::read_to_string(&path).unwrap_or_default();
    assert!(
        current.replace("\r\n", "\n") == text,
        "sdk/typescript/src/rl.ts is out of date, see tests/typescript.rs"
    );
}
