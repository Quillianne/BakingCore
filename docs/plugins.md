# Write a plugin

A plugin is a folder with a `baking.json` file. It can hold:

- a **process**, in JavaScript or as a program in any language, that follows the
  game and answers other plugins;
- **panels**, web pages shown in the app;
- **scenes**, web pages shown in OBS or above the game;
- **contracts**, which describe what it offers to other plugins;
- **extensions**, which it adds to a place that another plugin opened.

Everything is optional. [`goal-counter`](../examples/goal-counter) has a process
and a contract. [`goal-overlay`](../examples/goal-overlay) only has pages, and
uses what the first one provides.

## Start

You need Node.js 22 or later, and the `baking` tool. It is not published yet:
with Rust, `cargo install --path crates/cli` installs it from this repository.

```sh
baking create my-plugin
cd my-plugin
npm install
npm run watch
```

This makes a complete plugin in TypeScript, with a process, a panel, a scene and
a contract. In another terminal, `baking dev .` runs it with a simulated match.
`--name`, `--author`, `--id` and `--license` choose what `baking.json` says. The
identifier is definitive: the app takes another one for another plugin.

## Try the examples

You need Rust, and Node.js 22 or later. The game is not needed: `baking dev`
simulates a match.

```sh
npm ci --prefix sdk/typescript
npm install --prefix examples/goal-counter
cargo run -- dev examples/goal-counter examples/goal-overlay
```

This prints the address of each page. Open them in a browser, or add the scene
to OBS as a browser source. When you save a file, its plugin starts again and its
pages reload.

- `--scenario overtime` and `--speed 10` choose the match, as with `simulate`.
- `--game` follows the real game.

This example uses the SDK of this repository. A plugin of yours takes
[the one on npm](https://www.npmjs.com/package/@bakingcore/sdk):
`npm install @bakingcore/sdk`.

## `baking.json`

```json
{
  "id": "quillianne.session",
  "name": "Session",
  "version": "1.0.0",
  "api": 2,
  "author": "Quillianne",
  "license": "MIT",
  "logic": { "node": "dist/main.js" },
  "pages": {
    "main": { "kind": "scene", "title": "Session", "file": "main.html" }
  },
  "provides": ["contracts/session.json"],
  "uses": { "example.goals": "1.0" }
}
```

| Field | Meaning |
| --- | --- |
| `id` | Unique name with at least one dot, such as `author.plugin`. `baking.core` is taken by the app |
| `name`, `description`, `author` | Shown to users. `description` is optional. The catalogue also shows `README.md` and its pictures, see [its rules](https://github.com/Quillianne/baking-catalog#propose-a-plugin) |
| `version` | Version of the plugin, such as `1.2.0` |
| `api` | Version of the plugin API: `2`, or `1` to also run on the first betas |
| `license` | [SPDX identifier](https://spdx.org/licenses/) |
| `access` | What the plugin uses on the computer, and why. It informs the user and blocks nothing |
| `logic` | `{ "node": "main.js" }`, or `{ "executable": { "windows": "a.exe", "linux": "a" } }` |
| `web` | The folder of the pages, `web` by default. Nothing else is served |
| `pages` | Panels and scenes. `file` is relative to `web`. `editor` is for [scenes that the user can edit](#edit-a-scene) |
| `provides` | Contract files |
| `uses` | Contracts it needs, with the lowest version that is enough |
| `shortcuts` | [Keyboard shortcuts](#keyboard-shortcuts) that work even when the game is in front |
| `extends` | Entries added to the places of other plugins |
| `files` | Other files and folders that the plugin needs to run |
| `compiled` | Compiled files kept with the source code, and why |

The `title` of a page or of a shortcut is a text, or one per language with at least
English: `{ "en": "Overlay editor", "fr": "Éditeur d’overlays" }`. The app shows the
one in the user's language, or else the English one.

A plugin has the same rights on the computer as any program the user starts.
There is no sandbox.

## The process

```js
import { connect } from "@bakingcore/sdk";

const baking = await connect();

baking.game.onState((state) => { /* score, clock, players... */ }, { maxRate: 10 });
baking.game.onEvent((event) => {
  if (event.type === "goalScored") baking.log.info("Goal!");
});

await baking.ready();
```

Call `ready` once everything is set up: other plugins' calls wait until then. A
process that is not ready after 20 seconds is stopped. One that crashes starts
again, up to five times in a row.

The types in [`rl.ts`](../sdk/typescript/src/rl.ts) describe the state and the
events. `baking.storage` keeps values between two launches, and the folder named
by the `BAKING_DATA` environment variable is there for files.

`baking.secrets` keeps what gives access to an account, such as a key: a text that
is locked in the file, with a key that the system of the user keeps. Nobody can read
it from a copy of the files. The calls fail with the code `3` when the system
keeps no secrets, as on some Linux desktops: tell the user, and never write the
secret elsewhere. `get` gives `null` when the files come from another PC. Apps up to
0.2.0-beta.4 do not have this, and answer with the code `-32601`.

[`echo.rs`](../sdk/rust/examples/echo.rs) shows the same thing in Rust. For
another language, see [the protocol](plugin-protocol.md).

## Games on other PCs

The app can follow the games of several PCs, for a stream or a tournament. A
plugin has nothing to do: it receives the main match, which the user chooses.

A scene can have several links, and each follows the main match or always the
same PC. The page has nothing to do either: its `active` game is the one of its
link. A page that shows the data of a plugin's process has to choose it, since the
process does not know which link is open: publish one item for each game, and let
the page read the one of its `active` game.

To follow the other games too:

```js
baking.game.onSources((sources) => {
  for (const { id, name, active, connection } of sources) {
    console.log(id, name, active, connection);
  }
});
baking.game.onEvent((event, source) => console.log(source, event.type), {
  source: "all",
});
```

The `id` stays the same for a given PC, unlike its name. A few things differ from
the game of this PC:

- States come 60 times per second at most, and less often on a slow connection.
  Events all come, in order.
- What happens while the two PCs are disconnected is not sent afterwards. The
  state then says where the match is.
- `at` and `startedAt` follow the clock of the other PC.
- `onRaw` gives nothing.
- Commands are refused unless the user of the other PC allows them.

A plugin that knows other PCs, for instance those of a VPN, can suggest them with
`baking.suggestPcs([{ name, address }])`. The user still chooses one and types its
code.

### Use a plugin of another PC

Some things can only be done on the PC of the game, such as reading its files. A
plugin that is on both PCs can call itself there, or any other plugin of that PC.
In the contract, mark the functions that other PCs may call:

```json
"functions": {
  "list": { "remote": true, "description": "The files of this PC." }
}
```

Then give the game whose PC you mean, as with the other functions:

```js
await baking.call("example.files@1/list", null, { source: "active" });
```

The call goes to the plugin of this PC when the game runs here, so the same line
suits both. For another PC:

- Its user decides. They allow a plugin by accepting its proposal, or all of them
  at once by letting this PC control their game. Mark only what is harmless then:
  never let the input choose a path, for instance.
- `caller.pc` is the name of the PC that calls.
- The question and the answer hold at most 1 MB each. Work on the PC that has the
  data, and send the result.
- Only functions can be reached: the data, the storage and the extensions of a
  plugin stay on their PC.

Two errors ask something of the user. `ErrorCode.MissingThere` means that the
other PC does not have the plugin, or has a version older than the one you were
made for. `ErrorCode.RefusedThere` means that its user did not allow it. Offer a
button that proposes the plugin, then call again from time to time:

```js
import { ErrorCode } from "@bakingcore/sdk";

const askable = [ErrorCode.MissingThere, ErrorCode.RefusedThere];
if (askable.includes(error.code)) await baking.propose(source);
```

The user of the other PC sees one question, which installs or updates the plugin
from the catalogue and allows it. If they refuse, `propose` fails until their app
starts again.

### Show a page

`baking.pages.open("main")` shows a panel of your plugin, in the app or in the menu
above the game, wherever the user is looking. Call it only for what they have just
asked. Another plugin can take the user to your page through a function of your
contract that ends with this. The app then offers to go back to the page they were on.

### Settings

A page with `"kind": "settings"` holds the settings of your plugin. The app shows it
on its own *Settings* page, under the settings of BakingCore, so that the user always
knows where to look:

```json
"api": 3,
"pages": {
  "settings": { "kind": "settings", "title": "My plugin", "file": "settings.html" }
}
```

It is a panel like the others, but is not in the menu. A plugin has one at most, and
`title` is its name in the list. To lead there from another page of your plugin, call
`baking.pages.open("settings")`: the app then offers to go back. Keep on your other
pages what the user changes while they use them.

## Pages

A page imports the SDK from the app, with no build step:

```html
<script type="module">
  import { connect } from "/sdk.js";
  const baking = await connect();
</script>
```

Use relative addresses for the page's own files. It reconnects by itself when the
app restarts.

In the app, the address of a panel ends with `?language=en` or `?language=fr`,
the language that the user chose, and `prefers-color-scheme` follows their theme.
Give the page a background, since it is white otherwise. Links with
`target="_blank"` open in the browser.

The address of a scene may be seen on a stream. This is why scenes have fewer
rights:

| | Process | Panel | Scene |
| --- | --- | --- | --- |
| Follow the game, contracts and extensions | yes | yes | yes |
| Call functions | yes | yes | only those marked `"scene": true` |
| Send commands to the game | yes | yes | no |
| Use the storage | yes | yes | no |
| Keep secrets | yes | no | no |
| Publish values, answer calls and suggest PCs | yes | no | no |
| Show a panel, propose the plugin to another PC | yes | yes | no |
| Hear its shortcuts | yes | yes | yes |
| Get and renew the addresses of its scenes | yes | yes | no |
| Set the variants of its scenes | yes | no | no |

### Several scenes from one page

An editor lets the user make scenes that `baking.json` cannot know. The process
gives the list, and each scene gets its own address:

```js
await baking.pages.setVariants("main", [
  { id: "match", title: "During the match" },
  { id: "break", title: "Between matches" },
]);
```

The page reads `baking.variant` to know which one it shows. The app keeps the
list between launches and offers these scenes instead of the page alone. Scenes
that stay in the list keep their address, and those that leave it are closed.
`baking.pages.address("main", "match")` gives the address, and `renewAddress`
replaces it when it was seen on stream. Panels can call these two as well.

To let the user delete one from the *Overlays* page of the app, name the function that
does it. It has to be in a contract that your plugin provides:

```js
await baking.pages.setVariants("main", scenes, { remove: "you.scenes@1/remove" });
```

The app asks the user to confirm, then calls the function with the `id` of the scene:
`{ "id": "match" }`. The function deletes it, and calls `setVariants` again without it.
Without `remove`, only your plugin can delete them.

If the page shows nothing on its own, add `"onlyVariants": true` to it in
`baking.json`. While the list is empty, the app then offers to open the `editor` of
the page, if it names one, rather than an address that shows nothing.

### Edit a scene

If the user can change a scene, name the panel that does it as its `editor`:

```json
"pages": {
  "scene": { "kind": "scene", "title": "Overlay", "file": "scene.html", "editor": "editor" },
  "editor": { "kind": "panel", "title": "Overlay editor", "file": "editor.html" }
}
```

The *Overlays* page of the app then shows *Edit* next to the scene, or next to each
of its variants. The address of the panel holds `edit`, the name of the scene page,
and `variant` when there is one: `editor.html?language=en&edit=scene&variant=match`.
The panel loads again each time, so it should save as the user goes.

If the scene has `onlyVariants`, the page also offers to make another one. The address
then holds `create`, the name of the scene page, instead of `edit`:
`editor.html?language=en&create=scene`. A panel that only edits such scenes is not in the
menu of the app, since the *Overlays* page leads to it. The app adds a bar above it that
leads back to this page. Any other panel stays in the menu, and opens without `edit` nor
`create`.

Without an `editor`, the app only offers to show the scene.

### Above the game

The user can show one scene above the game, in a transparent window that lets
clicks through. It is the same page as in OBS. Keep the background of the page
transparent, and expect the size of the game, which is not always 16:9.

The user can also make it clickable, from the app or from the menu. If the scene names an
[`editor`](#edit-a-scene), the window then opens this panel in place of the scene.

The address of the panel then holds `inGame` instead of `edit`:
`editor.html?language=en&inGame=scene&variant=match`. The panel keeps its usual
rights. It should have a transparent background, draw the scene at the same place,
and save as the user goes: a shortcut can close it at any time. `window.close()`
gives the hand back to the game. So does Escape, unless the page calls
`preventDefault()` on it.

Without an `editor`, the scene itself becomes clickable, with the rights of a scene.

### In the menu above the game

A shortcut opens a menu above the game. It shows the panels of every active plugin,
at the same addresses as in the app, so there is nothing to declare. A panel should
fit in about 800 by 600 pixels, or less when the game's window is small, and it is
always dark there: follow `prefers-color-scheme`.

- A panel opens when the user chooses it, then stays open while the menu is closed.
  It may be open in the app at the same time.
- Escape closes the menu, unless the page calls `preventDefault()` on it or has a
  `<dialog>` open.
- The match goes on while the menu is open.
- Links with `target="_blank"` open in the browser, which the user then sees instead
  of the game.

## The accounts of the user

BakingCore keeps the accounts that the user plays with, on this PC or on a
console, so that no plugin has to ask who they are. Say that you read them:

```json
"uses": { "baking.accounts": { "version": "1.0", "optional": true } }
```

The user sees it before they install the plugin, whatever `access` says. An older
BakingCore has no accounts: with `optional`, the plugin still runs there and
receives nothing.

```js
baking.watch("baking.accounts@1/list", ({ mine, removed }) => {
  // mine: [{ id: "Steam|76561198000000000", name: "Quillianne" }]
});
```

The `id` is the `account` of a player of the game without its last part, which
tells the players of one console apart. `name` is `null` until it is known, and
can change. `removed` holds those that the user said are of someone else.

BakingCore adds the account that plays on this PC by itself. A plugin has two ways
to add another:

- `await baking.call("baking.accounts@1/add", { id, name })` when it is certain,
  such as after the user signed in to it. Only the process can call it. An account
  that the user removed stays so.
- `await baking.call("baking.accounts@1/propose", { id, name })` when it is only
  likely, or when the user said “That’s me” in a page. BakingCore asks them in its
  own window, never during a match. The call ends before the answer: `list` then
  changes if they say yes.

These are the accounts of the user of this PC. A plugin that follows the game of
another PC finds who plays there in the match. Scenes cannot read them.

`baking dev` keeps its own accounts, apart from those of the app. It says yes to every
proposal, and is the only one to keep the players of the simulator.

## Keyboard shortcuts

A shortcut works whichever window is in front, so also during a match:

```json
"shortcuts": {
  "pause": { "title": { "en": "Pause the match", "fr": "Mettre en pause" }, "default": "Control+Alt+KeyP" },
  "nextPlayer": { "title": "Follow the next player" }
}
```

```js
baking.shortcuts.onPress("pause", () => baking.game.pause());
```

The user can change or remove the keys of each one on the page of the plugin in the
app, and has to choose them when there is no `default`. To show the current keys in a
panel, use `watch`:

```js
baking.shortcuts.watch((shortcuts) => {
  for (const { name, title, keys, works } of shortcuts) { /* ... */ }
});
```

- Keys are written as in web pages, with their
  [codes](https://developer.mozilla.org/docs/Web/API/UI_Events/Keyboard_event_code_values).
  There must be `Control`, `Alt` or `Meta`, or a key from `F1` to `F24`, since a
  shortcut takes its keys from every other program while the plugin is on.
- `title` is the one of `baking.json`, in English if it has several languages.
- `works` is `false` when something else has the keys: another program, the in-game
  window, or a plugin that was added before.
- On Linux with Wayland, shortcuts only arrive while the game, or another window that
  goes through XWayland, is in front.
- Every open page and the process can listen. If both do the same thing when a key is
  pressed, it happens twice.
- `baking dev` does not listen to the keyboard. Type `author.plugin/pause` in its
  terminal to press a shortcut.

## Offer something to other plugins

A contract is a file that says what others can use, with
[JSON Schemas](https://json-schema.org). The app checks every value against it.

```json
{
  "name": "example.goals",
  "version": "1.0",
  "data": {
    "count": { "type": "object", "required": ["blue", "orange"] }
  },
  "functions": {
    "reset": { "description": "Goes back to zero." }
  },
  "points": {
    "sounds": { "type": "object", "required": ["file"] }
  }
}
```

The provider lists the file in `provides`, then:

```js
await baking.publish("example.goals@1/count", { blue: 1, orange: 0 });
baking.handle("example.goals@1/reset", (input, caller) => { /* ... */ });
```

Another plugin adds `"uses": { "example.goals": "1.0" }`, then:

```js
baking.watch("example.goals@1/count", ({ blue, orange }) => { /* ... */ });
await baking.call("example.goals@1/reset");
```

- `1` in `example.goals@1` is the major version. Raise the minor version when you
  add something, and the major one when you change or remove something.
- A plugin whose contract is missing does not run. To run without it, write
  `{ "version": "1.0", "optional": true }`.
- Only one active plugin can provide a contract. Anyone can write another
  provider for the same one.

### Extensions

A **point** is a place where other plugins add entries, for example the elements
an overlay editor can show. An entry is plain data in `baking.json`, so it works
even without a process:

```json
"extends": [
  { "point": "example.goals@1/sounds", "entry": { "file": "horn.ogg" } }
]
```

The plugin that opened the place receives all the entries, and again at each
change. `pluginName` is the name to show to users. `baseUrl` is where the files of
the other plugin's `web` folder are. It is different each time that plugin is
loaded, so an update of its files counts as a change too:

```js
baking.extensions("example.goals@1/sounds", (entries) => {
  for (const { plugin, baseUrl, entry } of entries) {
    console.log(plugin, baseUrl + entry.file);
  }
});
```

A plugin can have its own scene and also add elements to the overlay editor. Make
the editor optional, so that the scene works without it:

```json
"pages": { "main": { "kind": "scene", "title": "Scoreboard", "file": "main.html" } },
"uses": { "baking.overlay-editor": { "version": "1.0", "optional": true } },
"extends": [
  {
    "point": "baking.overlay-editor@1/elements",
    "entry": {
      "id": "score",
      "title": "Score",
      "module": "score.js",
      "size": { "width": 400, "height": 90 }
    }
  }
]
```

The elements wait until the user has the editor. The scene does not appear in it
by itself: to offer it there too, add it as an element.

An element that runs inside your page may need contracts that your manifest does
not mention. Say which plugin it comes from, and the manifest of that plugin is
checked instead:

```js
baking.watch("example.goals@1/count", listener, { for: plugin });
await baking.call("example.goals@1/reset", null, { for: plugin });
```

This only works for plugins that extend a point you opened. The limits of scenes
stay the same.

## Give it to others

```sh
baking check .
baking pack .
```

`check` runs the checks of the catalogue, without running the plugin. In a git
repository, it also looks for compiled files and for dependencies whose version
is not fixed.

`pack` builds the plugin, then writes a file such as `author.plugin-1.0.0.baking`:

1. It runs `npm ci` and the `build` script of `package.json`, and
   `cargo build --release` if there is a `Cargo.toml`. For another language, call
   its compiler from the `build` script.
2. It takes `baking.json`, the program, the `web` folder, the contracts, what
   `files` mentions, the licence and the README. Nothing else is in the package:
   a JavaScript process must be bundled in one file with its dependencies, as the
   template does.
3. It starts the result once, away from the source code, to be sure that nothing
   is missing.

To use the plugin in your own app, build it, then add its folder from the
*Plugins* page. The app copies the files that `pack` would take, so add it again
after a change. A JavaScript process that is not bundled needs its dependencies
in `files`, as in `goal-counter`.

A program is built on each system. Pack the plugin on Windows and on Linux, then
join both with `baking pack . --add other.baking`.

The app installs this file, and warns that nobody reviewed it. To offer the
plugin to everyone, propose it to the
[catalogue](https://github.com/Quillianne/baking-catalog): it reviews the source
code, then builds the package by itself. [The catalogue](catalog.md) explains how
the app trusts it.

### New versions

A contract follows stricter rules than the rest, since other plugins rely on it.
With the same major version, you can add an item, or a property to a value, and
accept more than before. You cannot remove anything, nor publish a value that
those who read it do not expect. `baking check . --previous old.baking` tells what
would break.

`api` is that of the app. The catalogue gives each app the last release that it can
run, so those that do not know version 2 keep the last one made for version 1.

| `api` | BakingCore | What it adds |
| --- | --- | --- |
| `3` | From 0.3.0 | Pages of settings |
| `2` | From 0.2.0-beta.4 | `"remote": true` on functions, `source` in `baking.call`, `baking.propose` and `baking.pages.open`. `baking.replays` is gone |
| `1` | From 0.2.0-beta.1 | |

## Licence

The SDKs, the template and the `bakingcore-api` crate are under the MIT licence.
You choose the licence of your plugin.
