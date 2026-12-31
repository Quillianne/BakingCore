// Opens the real app. Build it first with `npm run build:test`.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { once } from "node:events";
import { cpSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { dataFolder, install, openApp, until } from "./driver.mjs";

let app;

const isReady = () => app.run(`return Boolean(document.querySelector("main h1"))`);
const title = () => app.run(`return document.querySelector("main h1").textContent`);

before(async () => {
  // The first launch creates the folders.
  app = await openApp();
  await until(isReady);
  await app.close();
  install("test.probe", join(import.meta.dirname, "probe"));
  app = await openApp();
  await until(isReady);
});

after(() => app?.close());

test("changes language and theme at once", async () => {
  await app.click("nav > button:last-of-type");
  await app.click("main button", "Français");
  await app.click("main button", "Sombre");
  await until(async () => (await title()) === "Réglages");
  await until(() => app.run(`return matchMedia("(prefers-color-scheme: dark)").matches`));
});

test("shows a simulated match", async () => {
  await app.click("nav button", "En direct");
  await app.click("main button", "Lancer un match simulé");
  await until(() => app.run(`return document.querySelectorAll("main tbody th").length >= 4`));
  await app.click("main button", "Arrêter la simulation");
  await until(() => app.run(`return !document.querySelector("main table")`));
});

test("shows a code to link another PC", async () => {
  await app.click("nav button", "Autres PC");
  await app.click("main button", "Afficher un code");
  const code = () => app.run(`return document.querySelector("main output")?.textContent ?? ""`);
  await until(async () => /^\d{4}-\d{4}$/.test(await code()));
  await app.click("main button", "Masquer le code");
});

test("shows a scene above the screen during a simulated match", async () => {
  const inGame = async () => {
    const overview = await app.run(`return window.__TAURI_INTERNALS__.invoke("overview")`);
    return overview.inGame;
  };
  const isAt = (place, editing) => async () => {
    const now = await inGame();
    return now.place === place && now.editing === editing;
  };
  await app.click("nav button", "En direct");
  await app.click("main button", "Lancer un match simulé");
  await app.click("nav button", "Overlays");
  await app.click(".scene button", "Afficher sur le jeu");
  await until(isAt("shown", false), 30);
  await app.click("main button", "Modifier par-dessus le jeu");
  await until(isAt("shown", true));
  await app.click("main button", "Rendre la main au jeu");
  await until(isAt("shown", false));

  await app.click("main button", "Ouvrir le menu");
  await until(async () => (await inGame()).menu);
  await app.click("main button", "Rendre la main au jeu");
  await until(async () => !(await inGame()).menu);

  await app.click("main button", "Changer son raccourci");
  // On an AZERTY keyboard, the letter A is where a QWERTY one has Q.
  await app.click("main button", "Ctrl + Maj + O");
  await app.run(`
    document.querySelector('[aria-label="Raccourci du menu"]').dispatchEvent(
      new KeyboardEvent("keydown", { key: "a", code: "KeyQ", ctrlKey: true, altKey: true, bubbles: true }),
    );`);
  await app.click("main button", "Ctrl + Alt + A");
  await app.run(`document.activeElement.blur()`);
  await until(isAt("shown", false), 30);

  // The menu stays without a scene, as long as there is a match.
  await app.click(".back-bar button", "Overlays");
  await app.click("main button", "Masquer");
  await until(() => app.run(`return ![...document.querySelectorAll("main button")].some((button) => button.textContent === "Masquer")`));
  await until(isAt("shown", false));
  await app.click("nav button", "En direct");
  await app.click("main button", "Arrêter la simulation");
  await until(isAt("off", false));
});

test("offers to make a scene rather than an empty one", async () => {
  await app.click("nav button", "Overlays");
  await until(() => app.run(`return document.querySelectorAll("aside .item").length === 2`));
  await app.click("aside .item", "Made scene");
  await until(() => app.run(`return !document.querySelector(".scene .picture")`));
  const text = await app.run(`return document.querySelector(".scene").textContent`);
  assert.match(text, /Made scene/);
  assert.doesNotMatch(text, /Afficher sur le jeu|Copier/);
  await app.click(".scene button", "Créer un overlay");
  const address = () => app.run(`return document.querySelector("iframe:not([hidden])")?.src ?? ""`);
  await until(async () => (await address()).includes("create=made"));

  // It belongs to the overlays, so the menu does not have it.
  const menu = await app.run(`return document.querySelector(".tools").textContent`);
  assert.match(menu, /Panneau de test/);
  assert.doesNotMatch(menu, /Probe editor/);
  const current = `return document.querySelector("nav [aria-current]")?.textContent.trim()`;
  assert.equal(await app.run(current), "Overlays");
});

test("goes back to the overlays from an editor", async () => {
  await app.click("nav button", "Overlays");
  await app.click(".scene button", "Créer un overlay");
  await app.click(".back-bar button", "Overlays");
  await until(async () => (await isReady()) && (await title()) === "Overlays");
  assert.equal(await app.run(`return document.querySelector(".panels").hidden`), true);

  // A panel of the menu is not a part of the overlays.
  await app.click(".tools button", "Panneau de test");
  await until(() => app.run(`return Boolean(document.querySelector("iframe:not([hidden])"))`));
  assert.equal(await app.run(`return document.querySelector(".back-bar") === null`), true);
});

test("opens the page that edits a scene", async () => {
  const address = () => app.run(`return document.querySelector("iframe:not([hidden])")?.src ?? ""`);
  const edited = async () => new URL((await address()) || "none:").searchParams.get("edit");
  await app.click(".tools button", "Panneau de test");
  await until(async () => (await address()) !== "" && (await edited()) === null);

  // The page was already open, without a scene.
  await app.click("nav button", "Overlays");
  await app.click("aside .item", "Probe");
  await app.click(".scene button", "Modifier");
  await until(async () => (await edited()) === "scene");
  await app.enter("iframe:not([hidden])");
  await until(() => app.run(`return Boolean(window.baking)`));
  await app.run(`window.kept = true`);
  await app.enter(null);

  // Coming back from the menu keeps the page as it was.
  await app.click("nav button", "Plugins");
  await app.click(".tools button", "Panneau de test");
  await app.enter("iframe:not([hidden])");
  assert.equal(await app.run(`return window.kept`), true);
  await app.enter(null);
});

test("goes back from a page to the one that opened it", async () => {
  const back = () => app.run(`return document.querySelector(".back-bar")?.textContent.trim() ?? null`);
  const shown = () => app.run(`return document.querySelector("iframe:not([hidden])")?.src ?? ""`);
  await app.click("nav button", "Plugins");
  await app.click("main button", "Probe");
  assert.equal(await back(), "Plugins");
  await app.click("main .panel button", "Ouvrir");
  await until(async () => (await shown()).includes("/panel.html"));
  assert.equal(await back(), "Probe");

  // A plugin leads to its settings, next to those of the app.
  await app.enter("iframe:not([hidden])");
  await until(() => app.run(`return Boolean(window.baking)`));
  await app.run(`await baking.pages.open("settings")`);
  await app.enter(null);
  await until(async () => (await shown()).includes("/settings.html"));
  assert.match(await app.run(`return document.querySelector("aside [aria-current]").textContent`), /Panneau de test/);
  assert.equal(await back(), "Probe editor");
  await app.click("aside .item", "Général");
  await until(async () => (await shown()) === "");

  await app.click(".back-bar button");
  await until(async () => (await shown()).includes("/panel.html"));
  await app.click(".back-bar button", "Probe");
  await until(async () => (await title()) === "Probe");
  // The menu starts afresh.
  await app.click("nav button", "Réglages");
  assert.equal(await back(), null);
  assert.doesNotMatch(await app.run(`return document.querySelector(".tools").textContent`), /settings/i);
});

test("asks before an account is the user's", async () => {
  const text = (selector) =>
    app.run(`return document.querySelector(args[0])?.textContent ?? ""`, selector);
  const propose = async (name) => {
    await app.click(".tools button", "Panneau de test");
    await app.enter("iframe:not([hidden])");
    await until(() => app.run(`return Boolean(window.baking)`));
    await app.run(
      `await baking.call("baking.accounts@1/propose", { id: "PS4|123", name: args[0] })`,
      name,
    );
    await app.enter(null);
    await until(async () => (await text("dialog h2")).includes(name));
  };
  await propose("Refused");
  await app.click("dialog button", "Non");
  await until(async () => (await text("dialog")) === "");
  await propose("Quillianne");
  assert.match(await text("dialog"), /Probe.*PlayStation/);
  await app.click("dialog button", "Oui, c’est moi");

  await app.click("nav button", "Réglages");
  await app.click("aside .item", "Mes comptes");
  await until(async () => (await text("#accounts li")).includes("Quillianne"));
  await app.click("#accounts button", "Ce n’est pas moi");
  await until(async () => (await text("#accounts h3")) === "Retirés");

  // The app says it, whatever the author wrote.
  await app.click("nav button", "Plugins");
  await app.click("main button", "Probe");
  await until(async () => (await text("main")).includes("Tes comptes de jeu"));
});

test("listens to the shortcuts of plugins", async () => {
  const shortcut = async () => {
    const { plugins } = await app.run(`return window.__TAURI_INTERNALS__.invoke("overview")`);
    return plugins[0].shortcuts[0];
  };
  const isAt = (keys, works) => async () => {
    const now = await shortcut();
    return now.keys === keys && now.works === works;
  };
  const choose = (key, code) =>
    app.run(`
      const field = document.querySelector('[aria-label="Tester"]');
      field.click();
      await new Promise((resolve) => setTimeout(resolve, 100));
      field.dispatchEvent(new KeyboardEvent("keydown", {
        key: "${key}", code: "${code}", ctrlKey: true, altKey: true, bubbles: true,
      }));`);
  await until(isAt("Control+Alt+KeyP", true));
  await app.click("nav button", "Plugins");
  await app.click("main button", "Probe");

  // The in-game window has these keys, even while it is closed.
  await choose("a", "KeyQ");
  await until(isAt("Control+Alt+KeyA", false));
  await until(() =>
    app.run(`return document.querySelector("main").textContent.includes("déjà utilisées")`),
  );
  await app.click("main button", "Retirer");
  await until(isAt(null, false));
  await choose("k", "KeyK");
  await until(isAt("Control+Alt+KeyK", true));

  // The in-game window can take keys from a plugin, then give them back.
  const invoke = (command, values) =>
    app.run(`return window.__TAURI_INTERNALS__.invoke(...args)`, command, values);
  const window = async () => (await invoke("overview", {})).inGame;
  await invoke("start_simulation", { simulation: { scenario: "player", speed: 1 } });
  await invoke("show_in_game", { scene: { plugin: "test.probe", page: "scene", variant: null } });
  await until(async () => (await window()).place === "shown", 30);
  await invoke("set_in_game_shortcut", { shortcut: "Control+Alt+KeyK" });
  await until(isAt("Control+Alt+KeyK", false));
  await until(async () => (await window()).place === "starting", 30);
  await until(async () => (await window()).place === "shown", 30);
  assert.equal((await window()).shortcut, true);
  await invoke("set_in_game_shortcut", { shortcut: "Control+Alt+KeyA" });
  await until(isAt("Control+Alt+KeyK", true));
  await invoke("show_in_game", { scene: null });
  await invoke("stop_simulation", {});

  // Only Linux has a simple way to press the keys of the system.
  if (process.platform !== "linux") return;
  await app.click(".tools button", "Panneau de test");
  await until(() => app.run(`return Boolean(document.querySelector("iframe:not([hidden])"))`));
  await app.enter("iframe:not([hidden])");
  await until(() => app.run(`return window.pings === 0`));
  await until(async () => {
    execFileSync("xdotool", ["key", "ctrl+alt+k"]);
    return app.run(`return window.pings > 0`);
  });
  await app.enter(null);
});

test("opens the links of plugins in the browser", async () => {
  const asked = [];
  const site = createServer((request, response) => {
    asked.push(request.url);
    response.end("The browser is here.");
  }).listen(0, "127.0.0.1");
  await once(site, "listening");
  try {
    await app.click(".tools button", "Panneau de test");
    await until(() => app.run(`return Boolean(document.querySelector("iframe:not([hidden])"))`));
    await app.enter("iframe:not([hidden])");
    const address = `http://127.0.0.1:${site.address().port}/page?code=1&other=2`;
    await app.run(`document.querySelector("a").href = args[0]`, address);
    await app.press("a");
    // The browser of a new computer takes its time.
    await until(() => asked.includes("/page?code=1&other=2"), 60);
  } finally {
    await app.enter(null);
    site.closeAllConnections();
    site.close();
  }
});

test("saves the files that plugins give", async () => {
  await app.click(".tools button", "Panneau de test");
  await until(() => app.run(`return Boolean(document.querySelector("iframe:not([hidden])"))`));
  await app.enter("iframe:not([hidden])");
  await app.run(`
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob(["{}"], { type: "application/json" }));
    link.download = "probe.json";
    link.click();`);
  await app.enter(null);
  await until(() =>
    app.run(`return document.body.textContent.includes("Le fichier est dans ton dossier")`),
  );
});

test("shows a README without letting it do anything", async () => {
  await app.click("nav button", "Plugins");
  await app.click(".tabs button", "Catalogue");
  await app.click("main header button", "Actualiser");
  await until(() =>
    app.run(`return document.body.textContent.includes("Rien de nouveau dans le catalogue.")`),
  );
  await until(() => app.run(`return Boolean(document.querySelector("main article img"))`));
  const width = await app.run(`
    const picture = document.querySelector("main article img");
    await picture.decode();
    return picture.naturalWidth;`);
  assert.equal(width, 640);
  await app.click("main article h2 button", "Trap");
  await until(() => app.run(`return Boolean(document.querySelector(".readme"))`));

  const page = await app.run(`
    const readme = document.querySelector(".readme");
    const [picture, ...others] = readme.querySelectorAll("img");
    await picture.decode();
    return {
      title: document.querySelector("main h1").textContent,
      downloads: document.querySelector("main header").textContent.includes("téléchargements"),
      picture: picture.alt,
      others: others.length,
      code: readme.querySelector("code").textContent,
      active: readme.querySelectorAll("script, iframe, a, [onclick], [onerror]").length,
      links: [...readme.querySelectorAll(".link")].map((link) => link.textContent.trim()),
      trapped: window.trapped ?? null,
    }`);
  assert.deepEqual(page, {
    title: "Trap",
    downloads: true,
    picture: "one pixel",
    others: 0,
    code: "<script>shown</script>",
    active: 0,
    links: ["https://github.com"],
    trapped: null,
  });

  // A link that lies about where it goes is found out before the browser opens.
  await app.click(".readme .link");
  await until(() => app.run(`return Boolean(document.querySelector("dialog .address"))`));
  const address = await app.run(`return document.querySelector("dialog .address").textContent`);
  assert.equal(address, "https://evil.example/login");
  await app.click("dialog footer button");
  await until(() => app.run(`return !document.querySelector("dialog")`));
});

test("the page of a plugin cannot reach the app", async () => {
  await app.click(".tools button", "Panneau de test");
  await until(() => app.run(`return Boolean(document.querySelector("iframe:not([hidden])"))`));
  await app.enter("iframe:not([hidden])");
  await until(() => app.run(`return Boolean(window.baking)`));

  const page = await app.run(`
    return {
      language: new URLSearchParams(location.search).get("language"),
      dark: matchMedia("(prefers-color-scheme: dark)").matches,
    }`);
  assert.deepEqual(page, { language: "fr", dark: true });

  const results = await app.run(`
    const attempt = async (action) => {
      try {
        return String(await action());
      } catch {
        return "refused";
      }
    };
    const request = {
      cmd: "uninstall_plugin",
      callback: 1,
      error: 2,
      payload: { plugin: "test.probe" },
      options: { headers: {} },
      __TAURI_INVOKE_KEY__: "guess",
    };
    const post = (url) => () =>
      fetch(url + "/uninstall_plugin", {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          "Tauri-Callback": "1",
          "Tauri-Error": "2",
          "Tauri-Invoke-Key": "guess",
        },
        body: JSON.stringify(request.payload),
      }).then((response) => response.status);
    const quickly = (promise) =>
      Promise.race([promise, new Promise((_, refuse) => setTimeout(refuse, 2000))]);
    return {
      invoke: await attempt(() =>
        quickly(window.__TAURI_INTERNALS__.invoke(request.cmd, request.payload)),
      ),
      ipc: await attempt(() => quickly(post("ipc://localhost")())),
      http: await attempt(() => quickly(post("http://ipc.localhost")())),
      message: await attempt(() => {
        const text = JSON.stringify(request);
        window.ipc?.postMessage(text);
        window.webkit?.messageHandlers?.ipc?.postMessage(text);
        window.chrome?.webview?.postMessage(text);
      }),
      parent: await attempt(() => window.parent.document.title),
      top: await attempt(() => {
        window.top.location.href = location.href;
      }),
    };`);
  console.log(results);
  assert.equal(results.invoke, "refused");
  assert.equal(results.ipc, "refused");
  assert.equal(results.http, "refused");
  assert.equal(results.parent, "refused");

  // Whatever the page believes, the app did not move and the plugin is there.
  await new Promise((resolve) => setTimeout(resolve, 1000));
  await app.enter(null);
  const { plugins } = await app.run(`return window.__TAURI_INTERNALS__.invoke("overview")`);
  assert.equal(plugins.length, 1);
  await app.click("nav button", "Plugins");
  assert.equal(await title(), "Plugins");
});

/** Opens the app again with a plugin whose scenes can be deleted. */
async function openWithMaker() {
  await app.close();
  install("test.maker", join(import.meta.dirname, "maker"));
  const sdk = join(import.meta.dirname, "../../crates/host/assets/sdk.js");
  cpSync(sdk, join(dataFolder, "plugins/test.maker/sdk.js"));
  app = await openApp();
  await until(isReady);
}

test("deletes an overlay once the user agrees", async () => {
  await openWithMaker();
  await app.click("nav button", "Overlays");
  const list = () => app.run(`return document.querySelector("aside").textContent`);
  await until(async () => (await list()).includes("Unwanted"));
  await app.click("aside .item", "Unwanted");
  await until(() =>
    app.run(`return document.querySelector(".scene").textContent.includes("Supprimer")`),
  );
  await app.click(".scene button", "Supprimer");
  await app.click("dialog button", "Annuler");
  assert.match(await list(), /Unwanted/);

  await app.click(".scene button", "Supprimer");
  await app.click("dialog button", "Supprimer");
  await until(async () => !(await list()).includes("Unwanted"));
  assert.match(await list(), /Kept/);
  await until(() => app.run(`return !document.querySelector("dialog")`));
});

test("puts the tools of the menu in order", async () => {
  const tools = () =>
    app.run(`return [...document.querySelectorAll(".tools button")].map((e) => e.textContent)`);
  const [first, second, ...others] = await tools();
  await app.click("nav > button:last-of-type");
  await app.click("aside .item", "Ordre des outils");
  await app.click("#tools li:first-child button:last-child");
  await until(async () => (await tools())[0] === second);
  assert.deepEqual(await tools(), [second, first, ...others]);
  const overview = await app.run(`return window.__TAURI_INTERNALS__.invoke("overview")`);
  assert.equal(overview.settings.toolOrder.length, 2 + others.length);
});
