// Builds the installers of an older version, which updates itself from a server
// on this computer. Run it before `npm run installer`, for the tests next to it.
import { execFileSync } from "node:child_process";
import { globSync, mkdirSync, readFileSync, renameSync, rmSync } from "node:fs";
import { basename, join } from "node:path";
import { OLD_VERSION, SERVER, target, work } from "./shared.mjs";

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
for (const script of ["get-node.mjs", "list-licenses.mjs"]) {
  execFileSync(process.execPath, [join(app, "scripts", script)], { stdio: "inherit" });
}
const config = {
  version: OLD_VERSION,
  plugins: {
    updater: {
      pubkey: readFileSync(`${key}.pub`, "utf8"),
      endpoints: [`${SERVER}/latest.json`, `${SERVER}/beta/latest.json`],
      dangerousInsecureTransportProtocol: true,
    },
  },
};
tauri("build", "--config", "src-tauri/installer.conf.json", "--config", JSON.stringify(config));

// The next build clears some of these folders.
for (const file of globSync(join(target, `release/bundle/*/BakingCore_${OLD_VERSION}_*`))) {
  if (/\.(exe|deb|AppImage)$/.test(file)) renameSync(file, join(work, basename(file)));
}
