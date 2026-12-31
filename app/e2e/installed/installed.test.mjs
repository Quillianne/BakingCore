// Installs an older version, lets it update itself, then removes it. This
// changes the computer, so it only runs in the CI or when BAKING_INSTALL=1.
//
//   node e2e/installed/build-old.mjs
//   npm run installer
//   npm run test:installed -- nsis|deb|appimage
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  renameSync,
  rmSync,
} from "node:fs";
import { once } from "node:events";
import { createServer } from "node:http";
import { dirname, join } from "node:path";
import { after, before, test } from "node:test";
import { OLD_VERSION, PORT, SERVER, target, work } from "./shared.mjs";

if (!process.env.CI && !process.env.BAKING_INSTALL) throw new Error("this installs programs");

const kind = process.argv[2];
const app = join(import.meta.dirname, "../..");
const run = (program, ...args) => execFileSync(program, args, { encoding: "utf8" }).trim();
const powershell = (script) => run("powershell", "-NoProfile", "-Command", script);
const digest = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");

const programs = process.env.LOCALAPPDATA && join(process.env.LOCALAPPDATA, "BakingCore");
const image = join(work, "BakingCore.AppImage");
const { program, install, version, uninstall } = {
  nsis: {
    program: () => join(programs, "BakingCore.exe"),
    install: (file) => run(file, "/S"),
    version: () =>
      powershell(`(Get-Item '${join(programs, "BakingCore.exe")}').VersionInfo.ProductVersion`),
    // It copies itself elsewhere to remove its own file, and goes on from there.
    uninstall: () => run(join(programs, "uninstall.exe"), "/S"),
  },
  deb: {
    program: () => "/usr/bin/BakingCore",
    install: (file) => run("sudo", "apt-get", "install", "--yes", file),
    version: () => run("dpkg-query", "--show", "--showformat=${Version}", "baking-core"),
    uninstall: () => run("sudo", "apt-get", "remove", "--yes", "baking-core"),
  },
  appimage: {
    program: () => image,
    install: (file) => {
      copyFileSync(file, image);
      chmodSync(image, 0o755);
    },
    version: () => (digest(image) === digest(installer(newVersion)) ? newVersion : OLD_VERSION),
    uninstall: () => rmSync(image),
  },
}[kind];

const newVersion = readFileSync(join(target, "../Cargo.toml"), "utf8").match(
  /^version = "(.+)"$/m,
)[1];

function installer(version) {
  const folder = version === OLD_VERSION ? work : join(target, "release/bundle", kind);
  const extension = { nsis: ".exe", deb: ".deb", appimage: ".AppImage" }[kind];
  const name = readdirSync(folder).find(
    (name) => name.startsWith(`BakingCore_${version}_`) && name.endsWith(extension),
  );
  return join(folder, name);
}

process.env.BAKING_APP = program();
// Chooses the program when it is loaded.
const { APP, dataFolder, install: addPlugin, openApp, until } = await import("../driver.mjs");

/** What the plugin said when it last started. */
function plugin() {
  try {
    return JSON.parse(readFileSync(join(dataFolder, "files/test.installed/started.json"), "utf8"));
  } catch {
    return null;
  }
}

function isAlive(pid) {
  try {
    return process.kill(pid, 0);
  } catch {
    return false;
  }
}

function isUpdated() {
  try {
    return version() === newVersion;
  } catch {
    // The program is being replaced.
    return false;
  }
}

const isOpen = () => fetch(APP).then(() => true, () => false);

function kill() {
  if (kind === "nsis") return run("taskkill", "/F", "/IM", "BakingCore.exe");
  // The name that the system keeps is that of the program in the package.
  return run("pkill", "--signal", "KILL", "--exact", "BakingCore");
}

let window;
let server;

before(async () => {
  const site = join(work, "site");
  rmSync(site, { recursive: true, force: true });
  mkdirSync(site, { recursive: true });
  const file = installer(newVersion);
  copyFileSync(file, join(site, file.slice(dirname(file).length + 1)));
  execFileSync(process.execPath, [join(app, "scripts/publish.mjs"), site, SERVER], {
    stdio: "inherit",
    env: {
      ...process.env,
      TAURI_SIGNING_PRIVATE_KEY: readFileSync(join(work, "test.key"), "utf8"),
      TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "test",
    },
  });
  // Only for betas: the older version would not find it in the other list.
  mkdirSync(join(site, "beta"));
  renameSync(join(site, "latest.json"), join(site, "beta/latest.json"));
  server = createServer((request, response) => {
    const path = join(site, decodeURIComponent(request.url));
    if (!existsSync(path)) return response.writeHead(404).end();
    response.end(readFileSync(path));
  });
  await new Promise((resolve) => server.listen(PORT, "127.0.0.1", resolve));
});

after(async () => {
  await window?.close();
  server?.close();
});

const open = async () => {
  window = await openApp();
  await until(() => window.run(`return Boolean(document.querySelector("main h1"))`), 30);
};
/**
 * Opens the app as a user does. On Windows, the driver ends what the app has
 * started along with it, and that would include the installer of an update.
 */
async function openWithoutDriver() {
  const { pid } = plugin();
  const port = 9333;
  spawn(program(), {
    detached: true,
    stdio: "ignore",
    env: {
      ...process.env,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
    },
  }).unref();
  let page;
  await until(async () => {
    const pages = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json(), () => []);
    page = pages.find(({ type }) => type === "page");
    return page && plugin().pid !== pid;
  }, 30);
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await once(socket, "open");
  let calls = 0;
  const run = (script) =>
    new Promise((resolve) => {
      const id = ++calls;
      socket.addEventListener("message", function answer({ data }) {
        const message = JSON.parse(data);
        if (message.id !== id) return;
        socket.removeEventListener("message", answer);
        resolve(message.result?.result?.value);
      });
      const params = { expression: `(() => { ${script} })()`, returnByValue: true };
      socket.send(JSON.stringify({ id, method: "Runtime.evaluate", params }));
    });
  await until(() => run(`return Boolean(document.querySelector("main h1"))`), 30);
  return {
    run,
    click: (selector) => run(`document.querySelector(${JSON.stringify(selector)}).click()`),
    leave: async () => socket.close(),
    close: async () => socket.close(),
  };
}

const close = async () => {
  await window.close();
  window = undefined;
};

test("installs an older version", async () => {
  await install(installer(OLD_VERSION));
  assert.equal(version(), OLD_VERSION);
  await open();
  await close();
});

test("runs plugins with the Node.js it brings", async () => {
  const folder = join(work, "plugin");
  mkdirSync(folder, { recursive: true });
  for (const name of ["baking.json", "main.mjs"]) {
    copyFileSync(join(import.meta.dirname, "plugin", name), join(folder, name));
  }
  copyFileSync(join(app, "../sdk/typescript/dist/index.js"), join(folder, "sdk.js"));
  addPlugin("test.installed", folder);
  await open();
  await until(() => plugin()?.startsPrograms, 30);
  const { version, execPath, libraries } = plugin();
  console.log(execPath, version);
  const wanted = JSON.parse(readFileSync(join(app, "scripts/node.json"), "utf8")).version;
  assert.equal(version, `v${wanted}`);
  assert.match(execPath, /BakingCore[\\/]node[\\/]node(\.exe)?$/i);
  // Next to the folder of Node.js, wherever the system puts it.
  const licenses = readFileSync(join(dirname(execPath), "../THIRD-PARTY-LICENSES.txt"), "utf8");
  assert.match(licenses, /^svelte \d.+^tauri \d/ms);
  assert.doesNotMatch(libraries, /\.mount_|appimage_extracted/);
});

test("updates itself when asked", async () => {
  if (kind === "nsis") {
    await close();
    window = await openWithoutDriver();
  }
  const old = plugin().pid;
  await until(() => window.run(`return Boolean(document.querySelector(".top .update"))`), 30);
  // Leads to the part of the settings with the update.
  await window.click(".top .update");
  await until(() => window.run(`return document.querySelectorAll(".update").length === 2`), 30);
  // The page goes away with the app, so its answer may never come.
  window.click(".card .button.main", "").catch(() => {});
  await until(isUpdated, 60).finally(() => window.leave());
  window = undefined;
  await until(() => plugin()?.pid !== old, 60);
  await until(isOpen, 30);
  assert.ok(!isAlive(old));
});

test("leaves no plugin behind when it is killed", async () => {
  const { pid } = plugin();
  assert.ok(isAlive(pid));
  kill();
  await until(() => !isAlive(pid));
  await until(async () => !(await isOpen()));
});

test("is replaced while it runs", { skip: kind !== "nsis" }, async () => {
  await open();
  const { pid } = plugin();
  install(installer(newVersion));
  assert.ok(!isAlive(pid));
  assert.equal(version(), newVersion);
  await window.close();
  window = undefined;
});

test("goes away and leaves the user's data", async () => {
  uninstall();
  await until(() => !existsSync(program()), 30);
  if (kind === "nsis") await until(() => !existsSync(join(programs, "node")), 30);
  if (kind === "deb") assert.ok(!existsSync("/usr/lib/BakingCore"));
  assert.ok(existsSync(join(dataFolder, "core.sqlite")));
});
