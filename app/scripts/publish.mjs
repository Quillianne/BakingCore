// Signs installers for the updates of the app, and describes them in latest.json.
//
//   node scripts/publish.mjs <folder of the installers> <address they will have>
//
// The secret key comes from TAURI_SIGNING_PRIVATE_KEY, and its password, if it has
// one, from TAURI_SIGNING_PRIVATE_KEY_PASSWORD.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

/** What the app asks for, and the file that answers. */
const TARGETS = {
  "windows-x86_64-nsis": /_(.+)_x64-setup\.exe$/,
  "linux-x86_64-deb": /_(.+)_amd64\.deb$/,
  "linux-x86_64-appimage": /_(.+)_amd64\.AppImage$/,
};

const [folder, address] = process.argv.slice(2);
if (!folder || !address) throw new Error("give the folder of the installers and their address");
if (!process.env.TAURI_SIGNING_PRIVATE_KEY) throw new Error("there is no key to sign with");

const tauri = resolve(import.meta.dirname, "../node_modules/@tauri-apps/cli/tauri.js");
const platforms = {};
const versions = new Set();
const sums = [];
for (const name of readdirSync(folder).sort()) {
  const found = Object.entries(TARGETS).find(([, pattern]) => pattern.test(name));
  if (!found) continue;
  const [target, pattern] = found;
  if (platforms[target]) throw new Error(`there are several installers for ${target}`);
  const version = name.match(pattern)[1];
  versions.add(version);

  const file = join(folder, name);
  // The app refuses an older installer presented as a newer one.
  const sign = [tauri, "signer", "sign", "--app-version", version, file];
  execFileSync(process.execPath, sign, { stdio: ["ignore", "ignore", "inherit"] });
  platforms[target] = {
    url: `${address}/${encodeURIComponent(name)}`,
    signature: readFileSync(`${file}.sig`, "utf8"),
  };
  sums.push(`${createHash("sha256").update(readFileSync(file)).digest("hex")}  ${name}\n`);
}
if (versions.size !== 1) throw new Error(`expected one version, found: ${[...versions]}`);

const [version] = versions;
const latest = { version, pub_date: new Date().toISOString(), platforms };
writeFileSync(join(folder, "latest.json"), `${JSON.stringify(latest, null, 2)}\n`);
writeFileSync(join(folder, "SHA256SUMS"), sums.join(""));
console.log(`${version}: ${Object.keys(platforms).join(", ")}`);
