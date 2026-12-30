<p align="center">
  <img src="docs/images/banner.webp" alt="BakingCore: Rocket League tools that work together" width="100%">
</p>

<p align="center">
  <a href="https://github.com/Quillianne/BakingCore/releases"><b>Download</b></a> ·
  <a href="#what-you-can-do-with-it"><b>Plugins</b></a> ·
  <a href="#write-your-own"><b>Write a plugin</b></a> ·
  <a href="#documentation"><b>Documentation</b></a>
</p>

Overlays for your stream, statistics of your matches, replay analysis, controls for
casters: BakingCore puts them in one app, for Windows and Linux. Each one is a plugin.
You install those you want, and they use what the others know.

## One goal, everywhere at once

<p><img src="docs/images/one-goal.webp" alt="A goal in a simulated match. The overlay shows the scorer full screen, then a banner during the replay, while Replays names the goal and the assist, and the score changes on the Stream Deck." width="100%"></p>

Nobody pressed anything here. Brioche scores, and at the same moment the overlay
celebrates, Replays writes down who passed, and the score changes on the Stream Deck.
The marks under the scoreboard come from a fourth plugin, which counts the series.

<sub>Filmed from the real plugins during a simulated match. The pitch is a drawing, and all
the players in these pictures are invented.</sub>

## Plugins that know each other

Usually, each tool connects to the game on its own and keeps what it learns to itself.
Here, a plugin can share its data, offer functions, or leave a place where others add
something. The rest of the ecosystem can build on it.

<p><img src="docs/images/how-plugins-connect.webp" alt="BakingCore gives the match to every plugin. Replays gives key moments to Cast, the replay of each match to Session, and possession to Match elements. Tournament gives the series to Match elements. Session and Match elements add elements to Overlay Editor, which shows them in OBS or above the game. Stream Deck gathers the keys of the others." width="100%"></p>

Take a tournament night. **Tournament** counts the wins. **Match elements** draws them.
**Overlay Editor** puts them on screen, where you want. **Stream Deck** corrects the
score with one key. You enter the teams once.

The plugins of the project use the same API as yours, which can read the same data and add
to the same places. If a plugin needs another one, the app offers to install it too.

## What you can do with it

### Make an overlay, without code

<p><img src="docs/images/overlay-editor.webp" alt="Overlay Editor: elements on the left, the overlay in the middle, and the themes of the selected scoreboard on the right." width="100%"></p>

Start from a ready-made overlay or an empty one, and move everything with the mouse. It
follows the match by itself, from the kick-off to the final numbers. Show it in OBS, or
[above the game](docs/in-game.md).

<p><img src="docs/images/looks.webp" alt="The same goal in four overlays: Poster, Arena, Pill and Capsule." width="100%"></p>
<p align="center"><sub>The same goal, at the same moment, in four of the looks that come with Match elements.</sub></p>

### Know how you play

<p><img src="docs/images/my-matches.webp" alt="The statistics page of Session: win rate, averages per match, and wins and losses by day." width="100%"></p>

**Session** keeps your matches on your PC: results, averages, modes, and the players you
keep meeting.

<p><img src="docs/images/replays.webp" alt="The Replays page: timeline of the match, teams compared and key moments, with a camera bar at the top." width="100%"></p>

**Replays** shows how a match was played, live or from its replay. See the camera bar at the
top? It belongs to **Cast**, which adds it to this page.

### Run the show

<table>
  <tr>
    <td width="50%"><img src="docs/images/cast.webp" alt="The Cast panel, with the camera on Brioche."></td>
    <td width="50%"><img src="docs/images/stream-deck.webp" alt="Fifteen keys of a Stream Deck: score, clock, players, series, streak, pause and overlay screens. The key of Brioche is lit."></td>
  </tr>
  <tr>
    <td><b>Cast</b> drives the camera, the pause, the HUD and the replays.</td>
    <td><b>Stream Deck</b> gathers live keys from the others. Here too, the camera is on Brioche.</td>
  </tr>
</table>

### All the plugins of the project

| Plugin | |
| --- | --- |
| [Overlay Editor](https://github.com/Quillianne/baking-plugin-overlay-editor) | Build overlays with the mouse, for OBS or above the game |
| [Match elements](https://github.com/Quillianne/baking-plugin-elements) | Score, time, players, boost and goals, to place in overlays |
| [Session](https://github.com/Quillianne/baking-plugin-session) | Your matches and your statistics |
| [Replays](https://github.com/Quillianne/baking-plugin-replays) | Finds the replay of each match, and shows how it was played |
| [Cast](https://github.com/Quillianne/baking-plugin-cast) | Camera, pause, HUD and replay controls |
| [Tournament](https://github.com/Quillianne/baking-plugin-tournament) | The score of a series between two teams |
| [Stream Deck](https://github.com/Quillianne/baking-plugin-stream-deck) | The match and the other plugins on the keys of a Stream Deck, on Windows |

## Outside the game, and on your side

- **Nothing is injected.** BakingCore listens to the official
  [Stats API](https://www.rocketleague.com/en/developer/stats-api) of Rocket League. It
  adds nothing to the game and never opens its process.
- **No BakingCore account, no server.** Your matches stay on your PC. A plugin that
  uses the network has to say so, and you see it before you install it.
- **Several PCs, one match.** Play on one and stream from another, or follow every player
  of a tournament, at home or through Tailscale. [Link several PCs](docs/link.md).
- **Reviewed plugins.** The code of those in the
  [catalogue](https://github.com/Quillianne/baking-catalog) is read before it gets there.
  There is one reviewer for now, who is also the author of the plugins above. A plugin has the
  same rights as any program on your PC, so be careful with those from elsewhere.

## Get started

1. Download the installer from the
   [releases](https://github.com/Quillianne/BakingCore/releases), for Windows 10 and 11 or
   Linux. Windows warns you, since the installer has no certificate yet: choose *More
   info*, then *Run anyway*.
2. Open BakingCore. It offers to turn on the Stats API, which is off by default. Then
   restart Rocket League.
3. In *Plugins*, open the *Catalogue* and choose what you need. For a first overlay, take
   Match elements: Overlay Editor comes with it.

No game at hand? *Start a simulated match* plays an invented one, and every plugin
follows it.

> [!NOTE]
> BakingCore is in beta. It follows the real game, but some features were only tried with
> simulated matches so far. The notes of each release say which ones.

## Write your own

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
to start from, and `baking dev` runs it with a simulated match: you can write one without
opening the game.

**[Write a plugin →](docs/plugins.md)**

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

<sub>BakingCore is an independent project, not affiliated with Psyonix or Epic Games.</sub>
