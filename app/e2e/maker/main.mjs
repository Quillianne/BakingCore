// The test puts the SDK of the app here.
import { connect } from "./sdk.js";

const baking = await connect();
let made = ["Kept", "Unwanted"];
const save = () =>
  baking.pages.setVariants("made", made.map((title) => ({ id: title, title })), {
    remove: "test.maker@1/remove",
  });
baking.handle("test.maker@1/remove", async ({ id }) => {
  made = made.filter((title) => title !== id);
  await save();
});
await save();
await baking.ready();
