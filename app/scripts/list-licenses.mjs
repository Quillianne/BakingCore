// Writes the licences of everything that is compiled into the app, which the
// installers have to contain. Node.js comes with its own.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { build } from "vite";

const app = join(import.meta.dirname, "..");
/** Where src-tauri/installer.conf.json expects it. */
const target = join(app, "src-tauri/THIRD-PARTY-LICENSES.txt");

const packages = [...rustPackages(), ...(await webPackages())].sort((a, b) =>
  a.name < b.name ? -1 : a.name > b.name ? 1 : 0,
);
/** The packages that have exactly the same text. */
const texts = new Map();
for (const { name, version, files } of packages) {
  for (const file of files) {
    const text = file.replaceAll("\r\n", "\n").trim();
    texts.set(text, (texts.get(text) ?? new Set()).add(`${name} ${version}`));
  }
}

const line = "=".repeat(80);
writeFileSync(
  target,
  [
    "BakingCore contains these packages. Their source code is at the address next to",
    "each one, and their licences are below.\n",
    ...packages.map(({ name, version, license, address }) =>
      [name, version, `(${license})`, address].join(" "),
    ),
    ...[...texts].map(([text, users]) => `\n${line}\n${[...users].join(", ")}\n${line}\n\n${text}`),
    "",
  ].join("\n"),
);
console.log(`The licences of ${packages.length} packages are in ${target}`);

/** The crates that the program for this system contains. */
function rustPackages() {
  const run = (program, ...args) =>
    execFileSync(program, args, { cwd: app, encoding: "utf8", maxBuffer: 2 ** 28 });
  const system = run("rustc", "-vV").match(/^host: (.+)$/m)[1];
  const { packages, resolve } = JSON.parse(
    run("cargo", "metadata", "--locked", "--format-version=1", "--filter-platform", system),
  );
  const crates = new Map(packages.map((crate) => [crate.id, crate]));
  const nodes = new Map(resolve.nodes.map((node) => [node.id, node]));
  const found = new Set();
  function visit(id) {
    // What only runs during the build is not in the program.
    const isMacro = crates.get(id).targets.some(({ kind }) => kind.includes("proc-macro"));
    if (found.has(id) || isMacro) return;
    found.add(id);
    for (const { pkg, dep_kinds } of nodes.get(id).deps) {
      if (dep_kinds.some(({ kind }) => kind === null)) visit(pkg);
    }
  }
  visit(packages.find(({ name }) => name === "bakingcore-app").id);

  return [...found]
    .map((id) => crates.get(id))
    .filter(({ source }) => source)
    .map((crate) => ({
      name: crate.name,
      version: crate.version,
      license: crate.license ?? "see below",
      address: `https://crates.io/crates/${crate.name}/${crate.version}`,
      files: licenseFiles(crate),
    }));
}

function licenseFiles({ name, license, license_file, authors, manifest_path }) {
  const folder = dirname(manifest_path);
  const files = readdirSync(folder, { withFileTypes: true })
    .filter((file) => file.isFile() && /^(licen[sc]e|unlicense|copying|copyright|notice)/i.test(file.name))
    .map((file) => file.name);
  if (license_file && !files.includes(license_file)) files.push(license_file);
  if (files.length) return files.map((file) => readFileSync(join(folder, file), "utf8"));

  // Some crates only name their licence.
  const text = (license ?? "")
    .split(/ OR |\//)
    .map((id) => join(import.meta.dirname, "licenses", `${id}.txt`))
    .find(existsSync);
  if (!text) throw new Error(`${name} has no text for its licence, ${license}`);
  const owners = authors.length ? authors.join(", ") : `the authors of ${name}`;
  return [`Copyright (c) ${owners}\n\n${readFileSync(text, "utf8")}`];
}

/** The npm packages that the interface contains. */
async function webPackages() {
  const fileName = "licenses.json";
  const { output } = await build({
    root: app,
    logLevel: "error",
    build: { write: false, license: { fileName } },
  });
  const list = JSON.parse(output.find((file) => file.fileName === fileName).source);
  return list.map(({ name, version, identifier, text }) => {
    if (!text) throw new Error(`${name} has no text for its licence, ${identifier}`);
    const address = `https://www.npmjs.com/package/${name}/v/${version}`;
    return { name, version, license: identifier, address, files: [text] };
  });
}
