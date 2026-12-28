// Builds the installers of an older version, which updates itself from a server
// on this computer. Run it before `npm run installer`, for the tests next to it.
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { OLD_VERSION, SERVER, work } from "./shared.mjs";

const app = join(import.meta.dirname, "../..");
const tauri = (...args) =>
  execFileSync(process.execPath, [join(app, "node_modules/@tauri-apps/cli/tauri.js"), ...args], {
    cwd: app,
    stdio: "inherit",
  });

rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });
const key = join(work, "test.key");
tauri("signer", "generate", "--ci", "--password", "test", "--write-keys", key);
execFileSync(process.execPath, [join(app, "scripts/get-node.mjs")], { stdio: "inherit" });
const config = {
  version: OLD_VERSION,
  plugins: {
    updater: {
      pubkey: readFileSync(`${key}.pub`, "utf8"),
      endpoints: [`${SERVER}/latest.json`],
      dangerousInsecureTransportProtocol: true,
    },
  },
};
tauri("build", "--config", "src-tauri/installer.conf.json", "--config", JSON.stringify(config));
