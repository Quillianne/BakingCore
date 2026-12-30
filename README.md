# BakingCore

BakingCore connects to Rocket League through its official
[Stats API](https://www.rocketleague.com/en/developer/stats-api) and makes the
match available to plugins. It never injects anything into the game and never
opens its process.

The project is at an early stage. The app, the connection to the game, the match
simulator, the plugins and the link between PCs work, all tested with simulated
matches. The installers for Windows and Linux are published as betas, in the
[releases](https://github.com/Quillianne/BakingCore/releases).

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

## Above the game

On the *Overlays* page, *Show on the game* shows an overlay in a transparent window above
Rocket League, and clicks go through it.

Ctrl+Shift+O opens a menu above the game, with the panels of the plugins and the
choice of the overlay, which can be edited in place. The match goes on, but the mouse
and the keyboard go to the menu until Escape or the same shortcut. The shortcut can
be changed on the *Overlays* page. Without an overlay, the menu needs a game that the
app is connected to, and a plugin with a panel.

These windows only look at where the game's window is. They add nothing to the game
and never open its process.

| System | What to expect |
| --- | --- |
| Windows, *Borderless* or *Windowed* | Follows the game's window |
| Windows, *Fullscreen* | The overlay may stay hidden, and the menu does not open: the app then asks to choose *Borderless* |
| Linux, X11 | Follows the game's window |
| Linux, Wayland with KDE, Sway and others that have layer-shell | Covers the screen of the game. Needs the library `gtk-layer-shell` |
| Linux, Wayland with GNOME, or without this library | Goes through XWayland, without guarantee |
| macOS | Covers the screen during a simulated match, to try it |

On Wayland, the shortcut works while the game runs through XWayland, as it does with
Proton. If it does not, give the desktop a shortcut of its own that runs
`BakingCore --in-game-menu`. `--edit-in-game` edits the overlay without the menu.

Nothing here was tried with the real game yet, only with a window that stands in for
it, on Windows, X11 and Sway.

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

## With several PCs

A PC can follow the games of others, at home or through Tailscale. On the PC that
runs the game, then on the other with the address and the code shown:

```sh
cargo run -- link open
cargo run -- link join 192.168.1.20
```

[Link several PCs](docs/link.md) explains the rest, and what is shared.

## Write a plugin

A plugin follows the game, shows pages in the app, in OBS or above the game, and
can offer data and functions to other plugins. `baking create` makes one that
already works, and [Write a plugin](docs/plugins.md) explains the rest.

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
| `docs/stats-api.md` | What we learned about the game's API |
| `docs/catalog.md` | How plugins are published, updated and withdrawn |
| `docs/release.md` | How installers are made, tested and published |
| `docs/plugin-protocol.md` | To write plugins in any other language |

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

On Linux without a desktop, [`with-desktop.sh`](app/overlay/tests/with-desktop.sh)
starts what it needs, as [the CI](.github/workflows/ci.yml) does.

The last one opens the real app, on Linux only. It needs `WebKitWebDriver`, from
the package `webkitgtk-webdriver`, or `webkit2gtk-driver` before Ubuntu 26.04.

## Licence

GPL-3.0-or-later, see [LICENSE](LICENSE). `crates/api`, `sdk`, `template` and
`examples`, which plugins are built from, are under the MIT licence.
