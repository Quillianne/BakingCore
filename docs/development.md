# Work on BakingCore

## Open the app

It is made for Windows and Linux, and also runs on macOS to try it and to write
plugins. You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 22 or
later, and what [Tauri asks for](https://v2.tauri.app/start/prerequisites/) on
your system.

```sh
cd app
npm ci
npm run app
```

Without the game, choose *Start a simulated match*. To have something to show,
prepare the two example plugins, then add their folders from the *Plugins* page,
`examples/goal-counter` first:

```sh
npm ci --prefix sdk/typescript
npm install --install-links --prefix examples/goal-counter
```

## From a terminal

The `baking` tool does the same without a window. Start a simulated match:

```sh
cargo run -- simulate
```

Then follow it from another terminal:

```sh
cargo run -- watch
```

The simulator uses the same ports as Rocket League, so close the game first or
choose other ports. It has several scenarios: `player`, `spectator`, `overtime`,
`disconnect`, `offline`, `cancelled` and `replay`. `--speed 10` plays them ten
times faster.

You can also write your own. Everything is optional:

```json
{
  "view": "spectator",
  "teamSize": 3,
  "matchSeconds": 120,
  "steps": [
    { "at": 10, "do": "goal", "team": 0 },
    { "at": 25, "do": "demolition", "team": 1 },
    { "at": 40, "do": "disconnect", "seconds": 5 }
  ]
}
```

```sh
cargo run -- simulate my-match.json
```

## With the real game

The game's Stats API is off by default. This shows whether it is on, then turns
it on. The original file is saved and `--restore` puts it back.

```sh
cargo run -- setup
cargo run -- setup --enable
```

Restart the game, then use `watch` as above. To keep a match and play it again
later, with the names of the players replaced:

```sh
cargo run -- record match.jsonl
cargo run -- simulate --recording match.jsonl
```

## What is in here

| Folder | Content |
| --- | --- |
| `app` | The app: its interface in Svelte, and the Tauri program around it |
| `app/overlay` | The window above the game, which runs in its own process |
| `crates/protocol` | The game's messages, commands and recordings |
| `crates/core` | Connection, match model `rl@1`, distribution to subscribers |
| `crates/simulator` | Stands in for Rocket League |
| `crates/api` | What the app and the plugins share: match model, manifest, messages |
| `crates/host` | Loads plugins, runs them and connects them to each other |
| `crates/link` | Pairs PCs and shares the game between them |
| `crates/catalog` | Packages of plugins, and the signed list of those that were reviewed |
| `crates/cli` | The `baking` tool |
| `sdk` | To write plugins in JavaScript, TypeScript or Rust |
| `template` | What `baking create` copies |
| `examples` | Two small plugins without a build step |
| `docs` | The documentation, listed in the [README](../README.md#documentation) |

## Tests

`cargo test` runs every test but those of the app, without the game. Some need
Node.js 22 or later. For the app, from its folder:

```sh
npm run check
npm run build:test
cargo test --package bakingcore-app
npm test
```

And for the window above the game, which takes the mouse and the keyboard for a few
seconds, on Windows or X11:

```sh
cargo test --package bakingcore-overlay
```

On Linux without a desktop, [`with-desktop.sh`](../app/overlay/tests/with-desktop.sh)
starts what it needs, as [the CI](../.github/workflows/ci.yml) does.

The last one opens the real app, on Linux only. It needs `WebKitWebDriver`, from
the package `webkitgtk-webdriver`, or `webkit2gtk-driver` before Ubuntu 26.04.
