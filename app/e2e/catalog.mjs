// A signed catalogue with one plugin, whose README tries everything it can.
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { crc32, deflateSync } from "node:zlib";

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

/** A black picture of 640 × 360 pixels, the smallest cover. */
function cover() {
  const part = (type, content) => {
    const body = Buffer.concat([Buffer.from(type), content]);
    const [size, sum] = [Buffer.alloc(4), Buffer.alloc(4)];
    size.writeUInt32BE(content.length);
    sum.writeUInt32BE(crc32(body));
    return Buffer.concat([size, body, sum]);
  };
  const header = Buffer.from([0, 0, 2, 128, 0, 0, 1, 104, 8, 0, 0, 0, 0]);
  // Each line starts with a byte of its own.
  const pixels = deflateSync(Buffer.alloc(641 * 360));
  const signature = Buffer.from("\x89PNG\r\n\x1a\n", "latin1");
  return Buffer.concat([
    signature,
    part("IHDR", header),
    part("IDAT", pixels),
    part("IEND", Buffer.alloc(0)),
  ]);
}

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
  plugins: {
    "evil.trap": {
      repository: "https://github.com/evil/trap",
      cover: file("trap.png", cover()),
      releases: [release],
    },
  },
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
