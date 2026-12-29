# @bakingcore/sdk

Write plugins for [BakingCore](https://github.com/Quillianne/BakingCore), which makes
the match of Rocket League available through its official Stats API. A plugin follows
the game, shows pages in the app, in OBS or above the game, and shares data and
functions with other plugins.

`baking create my-plugin` makes a complete plugin that already uses this package. To
add it to one:

```sh
npm install @bakingcore/sdk
```

```js
import { connect } from "@bakingcore/sdk";

const baking = await connect();

baking.game.onEvent((event) => {
  if (event.type === "goalScored") baking.log.info("Goal!");
});

await baking.ready();
```

The same code works in the process of a plugin, with Node.js 22 or later, and in its
pages, which can also import it from the app at `/sdk.js`. The types of the state and
the events of the game come with it. BakingCore starts the plugin: `connect` fails
outside of it.

[Write a plugin](https://github.com/Quillianne/BakingCore/blob/main/docs/plugins.md)
explains the rest, and how to try a plugin without the game. For elements to place in
the overlay editor, see
[`@bakingcore/overlay-elements`](https://www.npmjs.com/package/@bakingcore/overlay-elements).

## Licence

MIT. You choose the licence of your plugin.
