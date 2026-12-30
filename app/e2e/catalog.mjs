// A signed catalogue with one plugin, whose README tries everything it can.
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const README = `# Trap

<script>window.trapped = "block"</script>

<img src="x" onerror="window.trapped = 'picture'">

Some <b onclick="window.trapped = 'inline'">bold</b> text, and
![a picture from elsewhere](https://evil.example/track.png).

- [script](javascript:window.trapped=1)
- [https://github.com](https://evil.example/login)

![one pixel](docs/pixel.png)

\`<script>shown</script>\`
`;
const PIXEL =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

const folder = mkdtempSync(join(tmpdir(), "baking-catalog-"));
const { publicKey, privateKey } = generateKeyPairSync("ed25519");
const key = Buffer.from(publicKey.export({ format: "jwk" }).x, "base64url").toString("hex");

/** Writes a file of the catalogue, and gives what the index says of it. */
function file(url, content) {
  writeFileSync(join(folder, url), content);
  const sha256 = createHash("sha256").update(content).digest("hex");
  return { url, size: Buffer.byteLength(content), sha256 };
}

const release = {
  version: "1.0.0",
  commit: "a".repeat(40),
  published: 1,
  package: file("trap.baking", "not opened here"),
  presentation: file(
    "trap.readme.json",
    JSON.stringify({ text: README, pictures: { "docs/pixel.png": PIXEL } }),
  ),
  api: 1,
  name: "Trap",
  description: "Tries to get out",
  author: "evil",
  license: "MIT",
};
const index = JSON.stringify({
  format: 1,
  number: 1,
  plugins: { "evil.trap": { repository: "https://github.com/evil/trap", releases: [release] } },
});
const signature = sign(null, Buffer.from(`BakingCore catalog\n${index}`), privateKey);
file("index.json", JSON.stringify({ index, signatures: [{ key, signature: signature.toString("hex") }] }));
file("downloads.json", JSON.stringify({ "evil.trap": 1234 }));

/** Makes the app read it. */
export const environment = {
  BAKING_CATALOG: join(folder, "index.json"),
  BAKING_CATALOG_PUBLIC_KEY: key,
  BAKING_CATALOG_DOWNLOADS: join(folder, "downloads.json"),
};
