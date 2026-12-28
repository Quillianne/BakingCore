// Copies the built SDK into the app, which serves it to pages at `/sdk.js`.
import { copyFileSync } from "node:fs";

const from = new URL("dist/index.js", import.meta.url);
const to = new URL("../../crates/host/assets/sdk.js", import.meta.url);
copyFileSync(from, to);
