// Says which Node.js runs it, each time it starts.
import { spawnSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { connect } from "./sdk.js";

const baking = await connect();
const { status } = spawnSync(process.execPath, ["--version"]);
const { version, execPath, pid } = process;
const libraries = process.env.LD_LIBRARY_PATH ?? "";
writeFileSync(
  join(process.env.BAKING_DATA, "started.json"),
  JSON.stringify({ version, execPath, pid, libraries, startsPrograms: status === 0 }),
);
await baking.ready();
