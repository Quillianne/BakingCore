# The catalogue

A plugin can do anything on the computer. The only protection is that its code was
read, so the app must be sure to install what was read.

1. The author proposes a public repository and an exact commit.
2. A reviewer reads the code, and accepts it. There is one for now, so the plugins
   of the project (`baking.…`) have no second reader.
3. The catalogue builds the package from that commit. Authors never send one.
4. It signs an index with the digest of each package. The app has the public key.
5. The app checks the signature, then the digest, before it opens anything.

The rules and the reviewed commits are in
[baking-catalog](https://github.com/Quillianne/baking-catalog).

## In the app

`HostOptions::catalog` says where the index is and which keys sign it.
`CatalogSource::official()` gives those of BakingCore, whose public key is written in
`crates/host/src/catalog.rs`. With `None`, there is no catalogue.

| `Host` | |
| --- | --- |
| `offers()` | What can be installed on this computer |
| `readme(plugin)` | Its README and pictures, ready to show |
| `cover(plugin)` | Its picture in the list, if it has one |
| `plan(plugin)` | What installing or updating it takes: other plugins to install, update or turn on. Explains why if it is impossible |
| `install_plan(plan)` | Does what the user agreed to, all or nothing |
| `refresh_catalog()` | Reads the index now, and tells whether it is new. It is also read at the start and every six hours |
| `install_package(file)` | Installs a `.baking` file, opened with `PackageFile::open` |
| `is_reviewed(file)` | Whether that file is one of the catalogue. If not, warn the user |
| `plugins()` | `reviewed` tells where a plugin comes from, and `update` the version to propose |

To try the app with a catalogue made on this computer, start it with the path of
its index in `BAKING_CATALOG` and its public key in `BAKING_CATALOG_PUBLIC_KEY`.
`BAKING_CATALOG_DOWNLOADS` can give the path of the numbers of downloads.
Only development builds read these variables.

A withdrawn version stops with the status `Block::Revoked`, even without a
network, and even if an older index comes back. This concerns the plugins that
come from the catalogue: it says nothing of a plugin installed from elsewhere.

## The page of a plugin

The app shows the README of a plugin and its pictures before it is installed. A
stranger wrote them, so:

- `baking` takes them from the reviewed commit, before the build. They are in a file next
  to the package, whose digest is in the signed index.
- The app never receives HTML. [`presentation.rs`](../crates/catalog/src/presentation.rs)
  turns the Markdown into a few kinds of blocks, and `Readme.svelte` shows them as
  text. Tags are left out.
- Pictures are PNG, JPEG, WebP or GIF, which their content decides, with a limit to their
  size. The app never asks another site for one.
- Only `http` and `https` links work. The app shows the whole address before it
  opens the browser.

A version published before this has no page until `check` lists its plugin again:
`build` then only takes the README, and the package does not change.

## The covers

The list shows a picture of each plugin, from the folder `covers` of the catalogue:
`author.plugin.png`, `.jpg` or `.webp`, in 16:9, from 640 × 360 to 1920 × 1080 pixels
and 300 KiB at most. `check` refuses the others. The signed index has their digest.

A cover is not part of a version: `publish` takes the new one even if there is nothing
to build. Its file goes next to the index, in `covers`.

The app downloads a cover once and keeps it, so that it shows without a network. A plugin
without a cover, or whose cover cannot be read, has a plain field with an icon.

## The downloads

`downloads`, in an `Offer`, comes from another file, which nothing signs: it is only
shown. GitHub counts updates and the checks of the catalogue too.

## The index

A JSON file with the index as text and its signatures (Ed25519), so that it can
be served from anywhere. [`index.rs`](../crates/catalog/src/index.rs) describes
its content. Every version of the app reads the same file: unknown fields are
ignored, and existing ones never change meaning.

`number` grows at each publication, and an app never goes back to a lower one.
The address of a package can be relative to that of the index.

GitHub serves the usual address from a cache, so it can be five minutes late. When
the user asks, the app first reads `CatalogSource::latest`, which is not, and the
usual address if that fails.

## Commands

A catalogue is a folder with `plugins/<id>.json`, `revoked.json`, `public-keys.txt`
and, for the pictures, `covers`.

| `baking catalog` | |
| --- | --- |
| `key <file>` | Makes a secret key in a file, and shows its public key |
| `check` | Checks the files and shows what is not published yet |
| `build <plugin>` | Gets the reviewed commit, checks it, builds and packs it |
| `publish --packages <folder>` | Writes the index and signs it with the key in `BAKING_CATALOG_KEY` |

`build` runs the code of plugins and `publish` holds the secret key. Never run
both on the same machine. `--index` gives the index already published. A path
works as well as an address, so everything can be tried on one computer.
