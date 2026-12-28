# BakingCore

BakingCore connects to Rocket League through its official
[Stats API](https://www.rocketleague.com/en/developer/stats-api) and makes the
match available to plugins. It never injects anything into the game and never
opens its process.

The project is at an early stage. The connection to the game and the match
simulator work. Loading plugins and the app itself come next.

## Try it without the game

With [Rust](https://rustup.rs) installed, start a simulated match:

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
| `crates/protocol` | The game's messages, commands and recordings |
| `crates/core` | Connection, match model `rl@1`, distribution to subscribers |
| `crates/simulator` | Stands in for Rocket League |
| `crates/cli` | The `baking` tool |
| `docs/stats-api.md` | What we learned about the game's API |

`cargo test` runs every test, without the game.

## Licence

GPL-3.0-or-later, see [LICENSE](LICENSE).
