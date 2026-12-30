<h1><img src="docs/images/icon.png" alt="" width="40" align="top"> BakingCore</h1>

An open source app for Rocket League on Windows and Linux: overlays for a stream,
statistics, replays, and controls to cast a match. Every feature is a plugin, and plugins
can use each other.

[Download](https://github.com/Quillianne/BakingCore/releases) ·
[Plugins](#plugins) ·
[Write a plugin](docs/plugins.md) ·
[Documentation](#documentation)

<p><img src="docs/images/overlay.webp" alt="An overlay: scoreboard, marks of the series, possession, boost of the players, player on camera and session numbers." width="100%"></p>

> [!NOTE]
> BakingCore is in beta. It follows the real game, but some features were only tried with
> simulated matches. The notes of each release say which ones.

## One overlay, four plugins

The overlay above looks like one thing. It was put together in Overlay Editor, but what it
shows comes from several plugins:

| On screen | Where it comes from |
| --- | --- |
| <img src="docs/images/part-score.webp" alt="Scoreboard: Croissants 2, Pretzels 2, 2:55 left" width="380"> | **Match elements** reads it from the game. |
| <img src="docs/images/part-series.webp" alt="Marks of the series: two wins for blue, one for orange" width="380"> | **Tournament** counts the wins of the series. Match elements draws them. |
| <img src="docs/images/part-possession.webp" alt="Estimated possession: 61% and 39%" width="380"> | **Replays** works out the possession during the match. Match elements draws it too. |
| <img src="docs/images/part-session.webp" alt="Record 6 to 3, win rate 67%, streak of one win" width="380"> | **Session** remembers the matches of the evening, and brings its own element. |

None of these plugins had to be built into another. Each one says what it shares, and the
others use it if it is installed. Any plugin can do the same, including one you write.

## Plugins

These are made by the project. You install only the ones you want, from the app.

| Plugin | What it does |
| --- | --- |
| [Overlay Editor](https://github.com/Quillianne/baking-plugin-overlay-editor) | Build overlays with the mouse, for OBS or [above the game](docs/in-game.md) |
| [Match elements](https://github.com/Quillianne/baking-plugin-elements) | Score, time, players, boost and goals, to place in overlays |
| [Session](https://github.com/Quillianne/baking-plugin-session) | Your matches and your statistics |
| [Replays](https://github.com/Quillianne/baking-plugin-replays) | Finds the replay of each match, and shows how it was played |
| [Cast](https://github.com/Quillianne/baking-plugin-cast) | Camera, pause, HUD and replay controls |
| [Tournament](https://github.com/Quillianne/baking-plugin-tournament) | The score of a series between two teams |
| [Stream Deck](https://github.com/Quillianne/baking-plugin-stream-deck) | The match and the other plugins on the keys of a Stream Deck, on Windows |

### Overlay Editor

Start from a ready-made overlay or an empty one, and move everything with the mouse. Match
elements comes with several themes, shown here on the right.

<p><img src="docs/images/overlay-editor.webp" alt="Overlay Editor, with an overlay open: elements on the left, the overlay in the middle, and the themes of the scoreboard on the right." width="100%"></p>

### Session

Your results, your averages and the players you often meet. It all stays on your PC.

<p><img src="docs/images/my-matches.webp" alt="The statistics page of Session: win rate, averages per match, and wins and losses by day." width="100%"></p>

### Replays

The goals, the passes, the possession and the boost used, live or from a saved replay. The
camera buttons at the top are not part of Replays: Cast adds them to this page.

<p><img src="docs/images/replays.webp" alt="The Replays page: camera buttons, timeline of the match, teams compared and key moments." width="100%"></p>

### Cast and Stream Deck

<table>
  <tr>
    <td width="50%" valign="top"><img src="docs/images/cast.webp" alt="The Cast panel, with the camera on Brioche."></td>
    <td width="50%" valign="top"><img src="docs/images/stream-deck.webp" alt="Keys offered by Session and by the overlays, in the Stream Deck panel."></td>
  </tr>
  <tr>
    <td>Cast changes the camera, pauses the match, hides the HUD and moves in a replay.</td>
    <td>Stream Deck offers keys from Cast, Replays, Session, Tournament and your overlays.</td>
  </tr>
</table>

## Install

1. Download the installer from the
   [releases](https://github.com/Quillianne/BakingCore/releases), for Windows 10 and 11 or
   Linux. It has no certificate yet, so Windows shows a warning: choose *More info*, then
   *Run anyway*.
2. Open BakingCore. It offers to turn on the Stats API, which is off by default. Then
   restart Rocket League.
3. In *Plugins*, open the *Catalogue*. For a first overlay, take Match elements: Overlay
   Editor comes with it.

To look around without the game, *Start a simulated match* plays an invented one.

## Good to know

- BakingCore uses the official
  [Stats API](https://www.rocketleague.com/en/developer/stats-api) of Rocket League. It
  does not inject anything into the game or open its process.
- There is no BakingCore account and no server. A plugin that uses the network has to say
  so before you install it.
- You can play on one PC and stream from another, or follow every player of a tournament.
  See [Link several PCs](docs/link.md).
- The code of the plugins in the [catalogue](https://github.com/Quillianne/baking-catalog)
  is read before they get there. There is one reviewer for now, who also wrote the plugins
  above. A plugin has the same rights as any program on your PC, so be careful with those
  you find elsewhere.

## Write a plugin

A plugin is a folder with web pages, a process in JavaScript or any other language, or
both. To read the series that Tournament counts, add
`"uses": { "baking.tournament": "1.0" }` to its `baking.json`, then:

```js
import { connect } from "@bakingcore/sdk";

const baking = await connect();

baking.watch("baking.tournament@1/series", (series) => {
  if (!series) return;
  const [first, second] = series.teams;
  console.log(`${first.name} ${first.wins} - ${second.wins} ${second.name}`);
});
await baking.ready();
```

What a plugin shares is described in a contract, with a version. Others rely on it without
knowing your code, and the app checks every value. `baking create` makes a complete plugin
to start from, and `baking dev` runs it with a simulated match, without the game.

The [guide](docs/plugins.md) starts from there.

## Documentation

| | |
| --- | --- |
| [Above the game](docs/in-game.md) | The overlay and the menu over Rocket League, on each system |
| [Link several PCs](docs/link.md) | Follow the game of another PC |
| [Write a plugin](docs/plugins.md) | The guide, from the first page to the catalogue |
| [Plugin protocol](docs/plugin-protocol.md) | To write plugins in any other language |
| [The catalogue](docs/catalog.md) | How plugins are published, updated and withdrawn |
| [The Stats API](docs/stats-api.md) | What we learned about the game's API |
| [Work on BakingCore](docs/development.md) | Build the app, use the simulator, run the tests |
| [Installers and versions](docs/release.md) | How installers are made, tested and published |

## Licence

GPL-3.0-or-later, see [LICENSE](LICENSE). `crates/api`, `sdk`, `template` and
`examples`, which plugins are built from, are under the MIT licence: you choose the licence
of your plugin.

BakingCore is an independent project, not affiliated with Psyonix or Epic Games. The
players and the teams in the pictures are invented.
