# Installers and versions

| System | File | Updates |
| --- | --- | --- |
| Windows 10 and 11 | `BakingCore_<version>_x64-setup.exe` | From the app. No administrator rights, now or later |
| Ubuntu 22.04, Debian 12 and later | `BakingCore_<version>_amd64.deb` | From the app, which asks for the password |
| Other Linux systems | `BakingCore_<version>_amd64.AppImage` | From the app, which replaces the file |

They contain the Node.js that runs plugins, so there is nothing else to install.
On Windows, the installer downloads WebView2 if it is missing, which is rare.
Uninstalling keeps the plugins and their data, unless the user ticks the box that
deletes them.

## Build them

On the system they are for, from `app`:

```sh
npm ci
npm run installer
```

They are written in `target/release/bundle`. Linux ones only run on systems at
least as recent as the one that built them, so the CI uses Ubuntu 22.04.

`src-tauri/installer.conf.json` has what only installers need. `npm run app` does
not read it, and runs plugins with the Node.js of the computer.

`scripts/list-licenses.mjs` writes `THIRD-PARTY-LICENSES.txt`, with the licence of
each package that the app contains. If a new one comes without the text of its
licence, the build stops: add this text to `scripts/licenses`.

`scripts/node.json` chooses the version of Node.js and the digests of its files.
`node scripts/get-node.mjs --latest` moves to the latest of the same major, to do
before each release. A new major is a change for plugins.

## Test them

[`installers.yml`](../.github/workflows/installers.yml) builds them for each pull
request that may break them, and
[`installed.test.mjs`](../app/e2e/installed/installed.test.mjs) then installs an
older version, runs a plugin, updates the app from a local server and removes it.
The installers can be downloaded from the page of the run.

Merging does not build them again. To have those of `main`, use *Actions*,
*Installers*, *Run workflow*. They are also built there on Mondays and Thursdays,
which keeps a recent cache for pull requests. A tag never uses this cache: it builds
everything from the start.

## How the app updates itself

At the start and every six hours, it reads a list, `latest.json`. If
there is a newer version, it says so, and does nothing until the user asks for it:
nobody wants the app to close during a match.

Each installer is signed with a secret key. The app has the public one, and
refuses a file without a good signature, or an old version presented as a new one.
This is unrelated to the signature that Windows shows, below.

There are two lists, and the version of the app decides which one it reads:

| Version | List | What it finds |
| --- | --- | --- |
| Stable, `1.2.0` | In the latest release, which is never a preview for GitHub | Stable versions |
| Beta, `1.2.0-beta.1` | In the release `beta`, which only holds this list | Betas, then the stable version that follows them |

When a version is published, [`beta.yml`](../.github/workflows/beta.yml) copies its
list to the release `beta`, unless a more recent beta is there. Never delete this
release or its tag. An app that moves from a beta to a stable version only finds
stable versions from then on: to try betas again, install one by hand.

## Before the first release

These steps are for the owner of the project.

1. **Make the repository public.** The app downloads updates without an account, and
   the GPL asks for the source code to be available.
2. **Make the key**, on your own computer:

   ```sh
   cd app
   npx tauri signer generate --write-keys ~/bakingcore-update.key
   ```

   It asks for a password, which can be left empty. The file is then enough to sign
   an update, so nobody else may ever read it. Keep it offline, in two places, with
   its password if it has one. Without them, no installed app can ever be updated
   again. Never put them in the repository.
3. **Write the public key**, the content of `bakingcore-update.key.pub`, in
   `plugins.updater.pubkey` of `app/src-tauri/tauri.conf.json`. Without it, the app
   never looks for updates and `release.yml` refuses to run.
4. **Give the secret key to GitHub**: in *Settings*, *Environments*, create `release`.
   Require your approval there, without *Prevent self-review* if you are alone,
   allow only the tags `v*`, and add the secret `TAURI_SIGNING_PRIVATE_KEY`, the
   content of the file. Add `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` only if the key has
   a password: with a wrong one, nothing can be signed.

## Release a version

A beta has a version such as `1.2.0-beta.1`, lower than `1.2.0` and higher than every
`1.1`. The number after `beta.` grows with each beta of the same version.

1. Change `version` in `Cargo.toml`, run `cargo check`, and commit both files.
2. Tag this commit `v<version>` and push the tag.
3. [`release.yml`](../.github/workflows/release.yml) builds, tests and signs, then
   prepares a draft with the installers, `latest.json` and `SHA256SUMS`. For a beta,
   the draft is a preview: leave it so.
4. Read the draft, correct its notes, and publish it. Apps see it within six hours.
   Betas need *Beta list* to have succeeded in *Actions*.

If a version is bad, publish a higher one. An app never goes back.

On Debian and Ubuntu, `apt` takes `1.2.0` for older than `1.2.0-beta.1`, and asks to
confirm when someone installs it by hand over the beta. The update from the app is
not concerned.

## Publish the baking tool

The catalogue does not compile `baking`: it downloads the one published here. In
*Actions*, *Tool*, *Run workflow* on `main` builds it for Linux and Windows, and
publishes it as a preview named `tool-<commit>`, with its `SHA256SUMS`. The app never
sees it. The catalogue then asks for this commit and these digests, as
[its guide](https://github.com/Quillianne/baking-catalog/blob/main/docs/setup.md#update-the-tool)
explains.

## Packages on npm

| Package | For | Folder |
| --- | --- | --- |
| `@bakingcore/sdk` | Writing plugins | `sdk/typescript` |
| `@bakingcore/overlay-elements` | Making elements for the overlay editor | `contract` of [baking-plugin-overlay-editor](https://github.com/Quillianne/baking-plugin-overlay-editor) |

They belong to the organisation `bakingcore` of npm. Publish the SDK first, since the
other one asks for it. In each folder, change `version` in `package.json`, commit, then:

```sh
npm ci
npm publish
```

The second folder has nothing to install, so `npm publish` is enough there. Add
`--dry-run` to see what would be sent. A published version can never be replaced:
correct a mistake with a higher one.

## The warning of Windows

Without a certificate, Windows shows *Windows protected your PC* when the installer
is opened, and the user has to choose *More info*, then *Run anyway*. A certificate
gives a name to the publisher. The warning still appears at first, and goes away as
people install the app.

| Option | Cost | Condition |
| --- | --- | --- |
| [SignPath Foundation](https://signpath.org/terms) | Free | Open source project, already released, with some reputation. Every release is approved by hand |
| [Certificate of an authority](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options) | About 150 to 300 $ a year | Proof of identity. The legal name is what Windows shows, not the pseudonym |
| [Azure Artifact Signing](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options) | About 10 $ a month | Individuals: United States and Canada only |

SignPath fits this project best, after a first release without a certificate.

`BakingCore.exe` and the uninstaller have to be signed while the installer is built,
with [`signCommand`](https://v2.tauri.app/distribute/sign/windows/), and the
installer itself before `publish.mjs`, whose signature covers the final file.
