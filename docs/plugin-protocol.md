# Plugin protocol

You only need this page to write a plugin without one of the SDKs. The types are
in [`rpc.rs`](../crates/api/src/rpc.rs).

## Connection

The app starts the process of a plugin with three environment variables:

| Variable | Content |
| --- | --- |
| `BAKING_URL` | Address of a local WebSocket |
| `BAKING_TOKEN` | Secret that identifies the plugin, different at each start |
| `BAKING_DATA` | Folder for the plugin's files, kept between updates |

A page finds its token after `#token=` in its own address, and connects to `/api`
on the same host.

Both sides send [JSON-RPC 2.0](https://www.jsonrpc.org/specification) messages,
one per text frame, without batches. A frame holds 16 MiB at most. The first
message must be `hello`, within five seconds:

```json
{ "jsonrpc": "2.0", "id": 1, "method": "hello", "params": { "token": "...", "protocol": 1 } }
{ "jsonrpc": "2.0", "id": 1, "result": { "plugin": "example.echo", "role": "logic", "version": "0.1.0" } }
```

The answer to a scene that has variants also holds `variant`.

The process then subscribes to what it needs and calls `ready`, within 20
seconds of its start.

The app sends a WebSocket ping every ten seconds. Most libraries answer by
themselves. The app closes a connection that stays silent for 35 seconds, and a
process that loses its connection is started again.

## Methods

An item is written `contract@major/item`, such as `example.goals@1/count`.

| Method | Parameters | Result |
| --- | --- | --- |
| `ready` | | `null` |
| `game.subscribe` | `source?`, `maxRate?`, `raw?` | `{ subscription }` |
| `sources.subscribe` | | `{ subscription }` |
| `game.send` | `command`, `source?` | `null` |
| `pcs.propose` | `source` | `null`, once the user of that PC can see it |
| `pcs.suggest` | `pcs`: each has `name` and `address` | `null` |
| `data.publish` | `item`, `value` | `null` |
| `data.subscribe` | `item`, `for?` | `{ subscription }` |
| `functions.call` | `item`, `input?`, `timeoutMs?`, `for?`, `source?` | What the function returned |
| `extensions.subscribe` | `point` | `{ subscription }` |
| `shortcuts.subscribe` | | `{ subscription }` |
| `unsubscribe` | `subscription` | `null` |
| `storage.get` | `key` | The value, or `null` |
| `storage.set` | `key`, `value` | `null` |
| `storage.delete` | `key` | Whether it existed |
| `storage.keys` | `prefix?` | List of keys |
| `secrets.get` | `key` | The text, or `null` |
| `secrets.set` | `key`, `value`: a text | `null` |
| `secrets.delete` | `key` | Whether it existed |
| `pages.open` | `page` | `null` |
| `pages.setVariants` | `page`, `variants`, `remove?` | `null` |
| `pages.address` | `page`, `variant?` | Full address of the scene |
| `pages.renewAddress` | `page`, `variant?` | The new address |
| `log` | `level`, `message` | `null` |

- `source` is `active` (by default), `all`, or the identifier of a game, found with
  `sources.subscribe`. There is one game for each PC. `active` is the main match,
  or the game chosen for the link that opened the page. This also applies to
  `sources.changed`, and to a command without `source`.
- `raw` only gives the messages of the game of this PC.
- `maxRate` is the most states per second: all of them if absent, none if zero.
- `command` has the format of the game: `{ "Command": "...", "Data": { ... } }`.
- `functions.call` with a `source` calls the plugin of the PC of that game. The
  manifest must mention the contract, but nobody has to provide it here. See
  [Use a plugin of another PC](plugins.md#use-a-plugin-of-another-pc).
- `timeoutMs` is 10 seconds by default and 60 at most.
- `for` is the plugin whose [element](plugins.md#extensions) needs this. It must
  extend a point of the caller, and its manifest is checked instead.
- `variants` is a list of `{ id, title }`, and `remove` a function that the plugin
  provides, see [Several scenes from one page](plugins.md#several-scenes-from-one-page).
- `level` is `debug`, `info`, `warn` or `error`.

[Pages have fewer rights](plugins.md#pages) than the process.

## Notifications

Those of a subscription hold its number and never come before the answer that
gives it.

| Method | Parameters |
| --- | --- |
| `game.state` | `subscription`, `source`, `state` |
| `game.event` | `subscription`, `source`, `event` |
| `game.raw` | `subscription`, `source`, `event`, `data` |
| `game.lost` | `subscription`, `count`: the reader was too slow and missed updates |
| `sources.changed` | `subscription`, `sources`: each has `id`, `name`, `active` and `connection` |
| `data.changed` | `subscription`, `item`, `value` |
| `extensions.changed` | `subscription`, `point`, `entries` |
| `shortcuts.changed` | `subscription`, `shortcuts`: each has `name`, `title`, `keys` and `works` |
| `shortcuts.pressed` | `subscription`, `shortcut`: its name |
| `stop` | None. The process has three seconds to end |
| `reload` | None. For pages, when their files changed |

`game.state` and those that end with `.changed` start with the current value, if there
is one. When values change faster than they are read, a reader
skips some and always ends up with the last one.

## Requests from the app

There is one, sent to the process that provides a function:

```json
{
  "jsonrpc": "2.0", "id": 7, "method": "functions.invoke",
  "params": {
    "item": "example.goals@1/reset",
    "input": null,
    "caller": { "plugin": "example.goal-overlay", "role": "panel" }
  }
}
```

`caller` also holds `for` when the call was made for the element of a plugin, and
`pc`, the name of a PC, when it comes from another one.
Answer with a `result` or an `error`. The app has already checked `input`
against the contract.

## Errors

Besides the usual JSON-RPC codes:

| Code | Meaning |
| --- | --- |
| 1 | This page or plugin is not allowed to do this, or the PC of this game takes no commands from here |
| 2 | The contract is not in the manifest, or has no such item |
| 3 | Nobody provides it at the moment |
| 4 | The other plugin did not answer in time |
| 5 | The value does not match the contract |
| 6 | The other plugin answered with an error |
| 7 | The game is not connected |
| 8 | The user of the other PC does not let this one use the plugin |
| 9 | The other PC does not have the plugin, or has too old a version |
