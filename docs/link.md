# Link several PCs

A PC can follow the Rocket League of others: a streaming PC and a gaming PC, or a
caster and the players of a match, in the same house or far apart. BakingCore runs
on each PC. A PC only shares its game, and each one runs its own plugins, which can ask
each other for something if the user allows it.

In the app, this is the *Other PCs* page. `baking link` does the same from a
terminal, as shown here.

## Follow another PC

On the PC that runs the game:

```sh
cargo run -- link open
```

It shows a code and the addresses of this PC. On the other PC, within ten minutes:

```sh
cargo run -- link join 192.168.1.20
```

It asks for the code, then shows what happens in the game. The code works once.
Afterwards, `link run` on each PC is enough to connect them again. To follow several
PCs, use `link open` on each and `link join` as many times.

The direction does not matter. If the PC with the game is the one that types the
code, use `link open --follow` on one and `link join <address> --share` on the
other. Give both `--share` and `--follow` for both directions.

| Command | Use |
| --- | --- |
| `link list` | Paired PCs, and the networks of this one |
| `link find` | PCs of the local network that wait for connections |
| `link set <pc> --share no` | Stop sharing, without undoing the pairing |
| `link set <pc> --commands yes` | Let a PC pause the game, move the camera, open its replays and use its plugins |
| `link set <pc> --address <address>` | Reach a PC elsewhere |
| `link send <pc> pause` | Send a command to the game of another PC |
| `link forget <pc>` | Undo the pairing |

These commands keep their own list of PCs, in `.baking-link` in the user's folder.
Only one can run at a time with the same folder. `--data` chooses another.

## Far apart

Both PCs need to be on the same private network, such as
[Tailscale](https://tailscale.com). On the PC that runs the game:

```sh
cargo run -- link open --network tailscale
```

Only the PCs of the Tailscale network can then reach it. On the other PC, type the
address shown, or the name that Tailscale gives to the PC. `link find` never sees
PCs through Tailscale. Opening a port of the router to the Internet is neither
needed nor recommended.

If a PC does not answer, check that its firewall lets BakingCore receive
connections. The port is 47812 unless `--port` says otherwise.

## Try it on one PC

With two simulated games, in four terminals:

```sh
cargo run -- simulate spectator
cargo run -- simulate player --websocket-port 5201 --tcp-port 5202
cargo run -- link open --network 127.0.0.1 --data one
cargo run -- link join 127.0.0.1 --data two --follow --websocket-port 5201 --tcp-port 5202
```

## What travels between PCs

- The state of the game, at most 60 times per second. On a slow connection the
  states in between are skipped, so the last one received is always recent.
- Every event, in order, while the two PCs are connected.
- The commands for the game, if the PC that runs it accepts them. A replay can only
  be opened by its name, never by a path.
- Calls to the plugins of the PC that runs the game, with their answers. Only the
  functions that a contract opens to other PCs can be called, and only by a PC
  whose commands are accepted, or for a plugin that the user allowed it.
- The name of a plugin that one PC proposes to the other. If the user accepts, their
  own PC downloads it from the catalogue: nothing to run ever travels.

Nothing else does: no file, not the data or the storage of plugins, not the raw
messages of the game, and not the games that a PC follows on others. A plugin can put
what it reads on its own PC in its answers, which is why the user decides.

## Security

- No port is open until the user asks for it, and they choose the network. In the
  app, it opens to show a code, and closes once there is neither a code to use nor
  a linked PC that needs it. Accepting a new PC has no effect on the others.
- One switch of the app stops every connection, without undoing any pairing.
- Each PC creates a key the first time. It never leaves the PC, and the fingerprint
  of its certificate identifies the PC from then on, whatever its address.
- The connection uses TLS 1.3, and each side checks the certificate of the other.
- The code is never sent. [SPAKE2](https://www.rfc-editor.org/rfc/rfc9382) proves
  that both PCs know it, for this very connection, so that nobody can stand in the
  middle. It stops working after five mistakes.
- Each PC decides what it shares and accepts, and can change its mind at any time.
- Whoever can read `link.json`, in the folder of the link, can pass for this PC.
  Only the user can read it on Linux. On Windows it has the permissions of their
  folder.

## In the code

`crates/link` holds all of this. The app starts a `Link` with its `Core`, and the
games of other PCs then appear in `Core::sources` like the local one. The comments
of `Link` describe the rest, and `crates/cli/src/link.rs` is an example. `wire.rs`
lists the messages.
