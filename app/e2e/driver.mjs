// Drives the built app through WebDriver, with WebKitWebDriver on Linux and
// msedgedriver on Windows. macOS has no driver for the web views of apps.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { cpSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { setTimeout as sleep } from "node:timers/promises";
import { environment } from "./catalog.mjs";

const PORT = 4444;
/** The local server of the app. */
export const APP = "http://127.0.0.1:47811";
const windows = process.platform === "win32";
const ELEMENT = "element-6066-11e4-a52e-4f735466cecf";

const application =
  process.env.BAKING_APP ??
  resolve(
    import.meta.dirname,
    "../../target/debug",
    windows ? "BakingCore.exe" : "BakingCore",
  );

// Windows always gives the app the real folder of the user, which tests must not
// touch.
if (windows && !process.env.CI) throw new Error("on Windows, these tests only run in the CI");
const home = windows ? process.env.LOCALAPPDATA : mkdtempSync(join(tmpdir(), "baking-"));

/** Where the app keeps everything. */
export const dataFolder = join(home, "io.github.quillianne.bakingcore");
mkdirSync(dataFolder, { recursive: true });
// Closing the window has to end the app.
writeFileSync(join(dataFolder, "settings.json"), JSON.stringify({ keepRunning: false }));

/** Gives the folder of a browser for Linux, which only asks for the page. */
function browser() {
  const folder = join(home, "browser");
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, "xdg-open"), '#!/bin/sh\nexec curl --silent "$1"\n', { mode: 0o755 });
  return folder;
}

/** Gives the folder of the settings of Linux, so that downloads stay out of the real one. */
function config() {
  const folder = join(home, "config");
  const downloads = join(home, "downloads");
  mkdirSync(folder, { recursive: true });
  mkdirSync(downloads, { recursive: true });
  writeFileSync(join(folder, "user-dirs.dirs"), `XDG_DOWNLOAD_DIR="${downloads}"\n`);
  return folder;
}

export async function openApp() {
  const [program, capabilities] = windows
    ? [
        "msedgedriver.exe",
        { browserName: "webview2", "ms:edgeOptions": { binary: application, args: [] } },
      ]
    : ["WebKitWebDriver", { "webkitgtk:browserOptions": { binary: application, args: [] } }];
  const driver = spawn(program, [`--port=${PORT}`], {
    stdio: "inherit",
    // Tauri only lets itself be driven when asked to.
    env: {
      ...environment,
      ...process.env,
      TAURI_AUTOMATION: "true",
      TAURI_WEBVIEW_AUTOMATION: "true",
      ...(windows
        ? {}
        : {
            XDG_DATA_HOME: home,
            XDG_CONFIG_HOME: config(),
            PATH: `${browser()}:${process.env.PATH}`,
          }),
    },
  });
  const root = `http://127.0.0.1:${PORT}`;

  async function send(method, path, body) {
    const response = await fetch(root + path, {
      method,
      body: body && JSON.stringify(body),
      headers: body ? { "content-type": "application/json" } : {},
      signal: AbortSignal.timeout(60_000),
    });
    const { value } = await response.json();
    if (!response.ok) throw new Error(`${value.error}: ${value.message}`);
    return value;
  }

  async function start() {
    await until(() => send("GET", "/status").then(() => true, () => false));
    const { sessionId } = await send("POST", "/session", {
      capabilities: { alwaysMatch: capabilities },
    });
    return `/session/${sessionId}`;
  }

  const session = await start().catch((error) => {
    // Otherwise the tests would wait for it forever.
    driver.kill();
    throw error;
  });

  async function leave() {
    if (driver.kill()) await once(driver, "exit");
  }

  return {
    /** Runs the body of a function in the page. It can use `await`. */
    run: (script, ...args) =>
      send("POST", `${session}/execute/async`, {
        script: `const done = arguments[arguments.length - 1];
          (async (...args) => { ${script} })(...arguments).then(
            (value) => done(value ?? null),
            (error) => done("error: " + error),
          );`,
        args,
      }),
    /** Goes into the frame that a selector finds, or back to the app. */
    async enter(selector) {
      const element =
        selector &&
        (await send("POST", `${session}/element`, { using: "css selector", value: selector }));
      const id = element ? { [ELEMENT]: element[ELEMENT] } : null;
      await send("POST", `${session}/frame`, { id });
    },
    async click(selector, text = "") {
      const script = `const found = [...document.querySelectorAll(args[0])]
        .find((element) => element.textContent.includes(args[1]));
        found?.click();
        return Boolean(found);`;
      await until(() => this.run(script, selector, text));
    },
    /** Clicks like the mouse, which some actions of the browser ask for. */
    async press(selector) {
      const element = await send("POST", `${session}/element`, {
        using: "css selector",
        value: selector,
      });
      await send("POST", `${session}/element/${element[ELEMENT]}/click`, {});
    },
    resize: (width, height) => send("POST", `${session}/window/rect`, { width, height }),
    screenshot: async () => Buffer.from(await send("GET", `${session}/screenshot`), "base64"),
    /** Lets go of an app that closes by itself, and may be open again. */
    leave,
    async close() {
      await send("DELETE", session).catch(() => {});
      // The driver is what ends the app, so it has to outlive it.
      await until(() => fetch(APP).then(() => false, () => true)).finally(leave);
    },
  };
}

export async function until(condition, seconds = 10) {
  for (let i = 0; i < seconds * 10; i++) {
    if (await condition()) return;
    await sleep(100);
  }
  throw new Error(`still waiting after ${seconds} seconds for: ${condition}`);
}

/**
 * Installs a plugin while the app is closed, since the window of the system that
 * chooses a folder cannot be driven. The app must have been opened once.
 */
export function install(id, folder) {
  const target = join(dataFolder, "plugins", id);
  mkdirSync(target, { recursive: true });
  cpSync(folder, target, { recursive: true, dereference: true });
  const registry = new DatabaseSync(join(dataFolder, "core.sqlite"));
  registry
    .prepare("INSERT OR REPLACE INTO plugins (id, position, enabled) VALUES (?, 1, 1)")
    .run(id);
  registry.close();
}
