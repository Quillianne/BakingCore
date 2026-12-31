# What we know about the Stats API

The [official reference](https://www.rocketleague.com/en/developer/stats-api)
lists the messages and commands. This page adds what it does not say. It comes
from two captures of the real game published with
[rlstatsapi](https://github.com/xentrick/rlstatsapi), one as a player and one
as a spectator, both through TCP and from an older version of the game.

| Observation | What BakingCore does |
| --- | --- |
| TCP messages follow each other with no separator. | Finds the end of each JSON object. |
| `Data` is JSON text inside a string, while the reference shows an object. | Accepts both. |
| Car fields that are zero or `false` are left out, including `Boost`. | An absent field of a visible car means zero. |
| As a player, your own car has these fields and an opponent's does not. | Marks a car without them as `hidden`. |
| `GoalScored` comes again at the end of the goal replay, with no scorer and no speed. | Sends `goalScored` once, then `goalReplayed`. |
| After the end of a match, the game shows goals again behind the final screens. A player saw the overlay follow them. | Keeps the final phase, score, players and clock. No event starts or ends these replays, and what happens in them has `inReplay`. |
| The file in the game's folder is a model. The game reads a copy, `TAStatsAPI.ini` in `Documents\My Games\Rocket League\TAGame\Config`, and makes it again after some updates. The reference does not say so: [rl-h2h](https://github.com/Florentde29/rl-h2h) describes it, and a player turned the API on by changing the copy alone. | Trusts the copy when there is one, and changes both. |
| `CrossbarHit` comes about 20 times in a row while the ball touches the crossbar. A player saw 24, and [chumstats](https://github.com/brendanwelsh/chumstats) measured about 20 in 0.2 seconds. | Sends `crossbarHit` once, with the force of the first. Another one needs half a second without any. |
| Car speeds fit km/h: supersonic cars are between 72 and 83. | Passes the value on. |

## Still to be checked with the real game

- the WebSocket, and whether `Data` is text there too;
- the order of the events around a match, a goal replay and a saved replay;
- whether a player gets the car fields of their teammates, boost included. A player
  told us so, but the reference keeps these fields for spectators, and the capture
  as a player is a 1v1. BakingCore passes on what comes, and the simulator sends
  them;
- whether `bReplay` is there during the replays shown after a match, as it is for the
  replay of a goal. BakingCore relies on it, or on `GoalReplayStart`;
- the commands, and whether TCP expects something after each one;
- whether several programs can connect at once;
- the encoding of player names with accents;
- whether the ports can be reached from Linux when the game runs in Proton;
- whether the shortcuts of plugins arrive while the game is in front;
- whether a scene shown above the game or in OBS keeps up during a whole match.

`baking record` answers most of these in one match.

## Known limit

The game names a saved replay only once, as it opens. After that, `bReplay` is the
same as during the replay of a goal. If BakingCore connects later, or if the game
opens the replay again after a jump, it relies on other signs: the same replay was
open a few seconds before, the clock moves, a round begins, or it lasts more than 20
seconds. This takes two or three seconds, and longer if the clock is stopped. None of
its goals counts in the meantime. The name of the replay is then unknown, unless it
was open just before.

We did not check with the real game that the clock stays still during the replay of a
goal, nor whether `Frame` and `Elapsed` are there too. If the clock does move, the
replay of a goal seen live is still not mistaken for a saved one.

A pause that began before the connection is not seen.
