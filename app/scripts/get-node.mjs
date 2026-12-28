// Downloads the Node.js that the installers contain, to run plugins.
//
// `node scripts/get-node.mjs --latest` moves to the latest version of the same
// major. A new major can break plugins, so it is chosen by hand in node.json.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const choice = join(import.meta.dirname, "node.json");
const { version, sha256 } = JSON.parse(readFileSync(choice, "utf8"));
/** Where src-tauri/installer.conf.json expects it. */
const target = join(import.meta.dirname, "../src-tauri/node");

if (process.argv.includes("--latest")) await choose();
else await download();

async function download() {
  const windows = process.platform === "win32";
  const system = { win32: "win-x64.zip", linux: "linux-x64.tar.xz" }[process.platform];
  if (!system || process.arch !== "x64") {
    throw new Error(`installers are not made on ${process.platform}-${process.arch}`);
  }
  const name = `node-v${version}-${system}`;
  const bytes = Buffer.from(await (await get(`v${version}/${name}`)).arrayBuffer());
  const digest = createHash("sha256").update(bytes).digest("hex");
  if (digest !== sha256[system]) throw new Error(`${name} is not the expected file: ${digest}`);

  const folder = join(tmpdir(), `baking-node-${process.pid}`);
  mkdirSync(folder);
  try {
    writeFileSync(join(folder, name), bytes);
    // The one of Windows reads zip files, unlike the one that comes with Git.
    const tar = windows ? join(process.env.SystemRoot, "System32", "tar.exe") : "tar";
    const root = name.replace(/\.(zip|tar\.xz)$/, "");
    const program = windows ? "node.exe" : "node";
    const inside = windows ? program : `bin/${program}`;
    execFileSync(tar, ["-xf", name, `${root}/${inside}`, `${root}/LICENSE`], { cwd: folder });
    rmSync(target, { recursive: true, force: true });
    mkdirSync(target);
    copyFileSync(join(folder, root, inside), join(target, program));
    chmodSync(join(target, program), 0o755);
    copyFileSync(join(folder, root, "LICENSE"), join(target, "LICENSE"));
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
  console.log(`Node.js ${version} is in ${target}`);
}

async function choose() {
  const major = version.split(".")[0];
  const sums = await (await get(`latest-v${major}.x/SHASUMS256.txt`)).text();
  const latest = sums.match(/node-v([\d.]+)-win-x64\.zip/)[1];
  const sha256 = {};
  for (const system of ["linux-x64.tar.xz", "win-x64.zip"]) {
    const line = sums.split("\n").find((line) => line.endsWith(`node-v${latest}-${system}`));
    sha256[system] = line.split(" ")[0];
  }
  writeFileSync(choice, `${JSON.stringify({ version: latest, sha256 }, null, 2)}\n`);
  console.log(`${version} -> ${latest}`);
}

async function get(path) {
  const response = await fetch(`https://nodejs.org/dist/${path}`);
  if (!response.ok) throw new Error(`${response.url}: ${response.status}`);
  return response;
}
