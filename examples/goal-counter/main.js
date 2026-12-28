import { connect } from "@bakingcore/sdk";

const baking = await connect();
let count = (await baking.storage.get("count")) ?? { blue: 0, orange: 0 };

async function update(next) {
  count = next;
  await baking.publish("example.goals@1/count", count);
  await baking.storage.set("count", count);
}

// `goalScored` never comes for a goal seen again in a replay.
baking.game.onEvent((event) => {
  if (event.type === "goalScored") {
    const team = event.data.scorer?.team === 1 ? "orange" : "blue";
    update({ ...count, [team]: count[team] + 1 });
  }
});

baking.handle("example.goals@1/reset", () => update({ blue: 0, orange: 0 }));

await update(count);
await baking.ready();
