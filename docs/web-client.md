# Browser client and static hosting

For everyday use, read [Getting started](getting-started.md). For installation,
use the [step-by-step web flasher guide](web-flasher.md). This page covers the
client's limits, packaging and hosting.

The browser client connects directly to a nearby radio. It needs no application
server, account, cloud database or uploaded recording. This guide describes the
client packaging and deployment boundary; it does not establish physical browser
flashing or Bluetooth compatibility on every computer.

## Receive tools and local media

The client includes receiver controls, sequential survey observations, Signals
diagnostics (levels, pulses, Morse, RTTY and PSK31), and shortcuts to the repeater
finder, GPS, band scope, frequency counter, tone search, ACARS, SSTV and event log.
Availability depends on the installed firmware and its feature profile. Signals
and repeater finding need a hacker build; repeater finding also needs directory
data and a position. Scope readback provides summary measurements, not a full
waterfall. The survey waterfall remains a history of sequential channel readings.

Decoded events can be read, followed while their tab is open, filtered by source
and exported as JSON. The browser retains at most 500 records and reports possible
polling gaps, resets and evictions. Ages are seconds before the browser read, not
UTC reception timestamps. Reconnecting clears prior-device history. Received
messages and any exported recordings remain private local data unless you share
them yourself.

SSTV lists four stored picture slots on layout 3. Downloads are read-only, show
progress, can be cancelled and export as PNG. Finalized partial pictures are
supported; a picture still being received must finish first. Headers are checked
again after transfer to reject an obviously changed slot, but this is not an
atomic snapshot. A full image is about 160 KiB and can take minutes over BLE.

Receive audio uses USB at 230400 baud, 12 kHz mono. Stop the survey before listening.
Audio holds the command link until Stop finishes, pausing controls, polling and
updates. Stop restores the original baud rate and authenticated session; a failed
restore disconnects the client and requires reconnecting. The first five minutes
are retained for WAV export. Missing wire frames insert silence; quiet intervals
are approximate and internal radio drops cannot all be detected. These recordings
are not an exact timing reference. Continuous receive audio and firmware updates
are unavailable over Bluetooth.

The optional firmware drawing is a 240 × 320 layout approximation using browser
fonts and icon boxes. Firmware readback omits bitmap images and some graph
primitives; it cannot verify boot art, the game screen or the physical display.
The demo supplies explicitly synthetic messages, an original generated picture
and a local 440 Hz tone without opening a radio or microphone.

These additions run in the browser and require no firmware flash or additional
MCU space. They do not alter compiled boot artwork or the selected radio theme.

## Connecting and updating

Use desktop Chrome over HTTPS, or a locally served development copy on
`http://localhost`. Grant access through the browser's device chooser after
pressing Connect. A USB programming cable uses Web Serial. Close other programs
that hold the port first. Browser and operating-system support must be checked
on the actual computer. See Chrome's [Web Serial documentation](https://developer.chrome.com/docs/capabilities/serial).

Bluetooth control uses the radio's BT513 BLE UART service `FFE0` and characteristic
`FFE1`, where available. It is for control and telemetry only. It does not carry
firmware updates, and Bluetooth Classic pairing alone does not supply that BLE
service. Web Bluetooth also requires a secure context and an explicit device
selection. See Chrome's [Web Bluetooth documentation](https://developer.chrome.com/docs/capabilities/bluetooth).

Firmware flashing requires the USB cable and a compatible installed layout 3.
Initial migration from stock firmware requires the native Ferrite Console; the
browser update flow does not perform that migration. Keep the same-radio backups
and follow the [installation and recovery guide](install-recovery.md) before an
update. The community catalog images are unsigned. A matching SHA-256 detects a corrupted or
unexpected download; it is not a cryptographic signature or proof of publisher
authenticity.

Published neutral images contain the community defaults. Personal boot art,
station configuration and licensed game assets belong in the operator's locally
built image; they are not supplied by this site's catalog. A local file can be
selected without uploading it. Select the intended image deliberately before
starting an update.

Device data and selected files stay in the browser unless the operator explicitly
exports them. Loading a hosted page and fetching catalog firmware still makes
ordinary HTTPS requests to its host. GitHub Pages records visitor IP addresses
for security purposes; this client does not add analytics or a telemetry upload
service. See [GitHub's Pages data-collection explanation](https://docs.github.com/en/pages/getting-started-with-github-pages/what-is-github-pages#data-collection).

## Local build and preview

Node 24 is the CI runtime. No package installation, firmware toolchain, radio or
release token is needed to test or build an offline preview:

```sh
node --test web/test/*.test.mjs
node web/scripts/build.mjs --output out/web-preview
python -m http.server 8080 --directory out/web-preview --bind 127.0.0.1
```

Open `http://localhost:8080`. The Python server is an optional local preview tool,
not a deployed backend. Choose a fresh output directory for each build; the build
refuses to overwrite an existing directory. `--source PATH/TO/web` can package a
different checkout, whose sibling `notices` directory must contain the three
required legal notices. The default catalog is exactly
`{"schema":1,"releases":[]}`. With no published firmware releases, the client
offers the local-file path without inventing a latest download.

The output contains only the allowlisted HTML, CSS, JavaScript modules, favicon,
optional web manifest, the three legal notices, generated catalog and verified
neutral firmware files. Tests, scripts, repository contents, arbitrary assets,
local captures and operator profiles are not copied. Symlinks and hard links in
included assets are rejected. There is no recursive copy of the checkout.

This is a static client, without an offline service worker. A local preview and
local firmware file can operate without internet access; a hosted first visit or
catalog download needs access to the host. Do not rely on an incidental browser
cache as an offline installation method.

The optional browser smoke check uses Playwright, a built static site and synthetic
demo data. It never accepts a hardware device chooser:

```sh
node web/browser-tests/smoke.mjs out/web-preview out/web-browser-checks
```

Install Playwright in your development environment first, or set
`RT950_PLAYWRIGHT_ENTRY` to its module entry. `RT950_BROWSER_CHANNEL` can select
an installed Chromium browser, for example `msedge`. These checks do not
establish physical USB/BLE compatibility or a real firmware installation.

## Published firmware catalog

Maintainers can build the release-enabled site with:

```sh
node web/scripts/build.mjs --output out/web-site --github OWNER/REPOSITORY --channel stable
```

`GH_TOKEN`, when needed, is read only by that build process. The GitHub Actions job
uses its short-lived repository token with `contents: read`; no PAT or GitHub API
credential is put in the client. Build-time downloads use the
[GitHub release asset API](https://docs.github.com/en/rest/releases/assets).
The API token is not forwarded to redirected binary-storage hosts.

The Pages workflow normally reads firmware releases from its own repository.
To use a separate firmware repository, set the optional Actions repository
variable `WEB_FIRMWARE_REPOSITORY` to `OWNER/REPOSITORY` in the repository that
deploys the web client. The workflow passes it to the build in a quoted environment
variable. Leaving it unset or empty preserves the default of `github.repository`.
The separate firmware repository and the releases offered to users must be public;
this workflow does not grant access to another private repository. Do not add a
personal access token to the browser or published files.

Each firmware release must be published, with these attached assets:

- `manifest.json` in the existing release-bundle format, including
  `implementation_commit`, `upstream_revision` and `profiles`.
- `SHA256SUMS` (or `SHA256SUMS.txt`) containing the manifest and firmware hashes.
- `rt950-community-tx-bench-unsigned.ffw` for the `tx-bench` profile and/or
  `rt950-community-rx-game-unsigned.ffw` for `rx-game`.

Each selected manifest profile must supply its exact `firmware_name`,
`firmware_sha256` and 16-character hexadecimal `build_id`. The builder checks the
manifest hash, agreement between manifest and checksum list, declared download
sizes and actual firmware hashes. A malformed firmware release fails the build;
it is not silently relabeled as an empty catalog. A release without a manifest is
treated as a non-firmware release. Hashes and the manifest share the publisher's
trust boundary; this mechanism does not authenticate a malicious publisher.

Only the two neutral profile kinds and exact filenames are accepted. Other
manifest profiles are ignored and never downloaded or serialized. The raw
manifest, checksum list, private metadata and source archives are not mirrored.
The source release should retain its source archive and notices for review and
license compliance; the catalog links back to that release.

`stable` excludes drafts and prereleases. The explicit `experimental` channel
includes published prereleases, marked `prerelease: true`, alongside stable
releases; drafts are always excluded. The builder selects at most three eligible
firmware releases, newest publication first, from the most recent 100 API
entries. Metadata is bounded to 512 KiB per file, firmware to 4 MiB per image.
Portable tag names, duplicate checks and fixed filenames prevent asset names
from becoming arbitrary output paths.

The generated `catalog.json` schema is:

```json
{
  "schema": 1,
  "releases": [{
    "tag": "v1.0.0",
    "name": "Example release",
    "publishedAt": "2026-12-03T12:00:00Z",
    "prerelease": false,
    "notesUrl": "https://github.com/OWNER/REPOSITORY/releases/tag/v1.0.0",
    "assets": [{
      "name": "rt950-community-rx-game-unsigned.ffw",
      "url": "firmware/v1.0.0/rt950-community-rx-game-unsigned.ffw",
      "sha256": "<64 lowercase hexadecimal characters>",
      "bytes": 123456,
      "kind": "rx-game",
      "buildId": "0123456789abcdef"
    }]
  }]
}
```

The example is illustrative, not a published release. Asset URLs are relative
under `firmware/`. Browser downloads therefore use the site's own origin, without
GitHub API or release-asset CORS dependencies. The browser also validates the
selected catalog asset before updating.

## GitHub Pages deployment

The [web workflow](../.github/workflows/web-client.yml) is separate from firmware
CI. Pull requests run the Node tests and upload an offline preview artifact,
without release credentials. Deployment checks out the exact commit tested by
that workflow, then builds a separate artifact containing only the static site.

Deployment remains disabled until a maintainer enables Pages with **GitHub
Actions** as the publishing source and sets the repository variable
`WEB_PAGES_ENABLED` to `true`. The workflow does not change repository visibility
or enable Pages implicitly. The `github-pages` environment can require a reviewer.
See [GitHub's custom Pages workflow guide](https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages).

Once enabled, deployment triggers are:

- A manual **Web client** run with a reviewed `ref`, `deploy: true` and an explicit
  `stable` or `experimental` channel. The default manual run only tests and builds.
- A push to `main` changing the web client, its workflow, this guide or notices.
- A published release in the repository running this workflow. This rebuilds the
  current default-branch client, so an old firmware tag need not contain the web
  application.

Automatic runs use `WEB_RELEASE_CHANNEL`, defaulting to `stable`. Release
publication, not a draft or an untracked local build, adds a downloadable image.
Deleting or editing a release is not itself a deployment trigger; run a manual
deployment to refresh a removed or changed catalog entry. Repository privacy does
not imply that a configured Pages website is private: review the intended audience
before enabling it.

### Refreshing releases from another repository

When `WEB_FIRMWARE_REPOSITORY` points elsewhere, a release in that other repository
does **not** trigger this workflow automatically. The deployed catalog and firmware
downloads are built into the Pages artifact; the browser does not query GitHub for
new releases on each visit.

1. Publish the reviewed firmware release in the public firmware repository with
   the manifest, checksums and neutral package assets described above. Drafts are
   excluded, and a prerelease requires the `experimental` channel.
2. In the web client's repository, set `WEB_FIRMWARE_REPOSITORY` to that public
   `OWNER/REPOSITORY`. Use `WEB_RELEASE_CHANNEL` for the desired channel on automatic
   builds. Changing either variable does not itself rebuild the site.
3. Open **Actions → Web client → Run workflow** in the web client's repository.
   Select a reviewed client `ref`, set `deploy` to `true`, and explicitly choose
   `stable` or `experimental`. A manual run uses this channel choice rather than
   `WEB_RELEASE_CHANNEL`.
4. Wait for both checks and deployment to succeed, reload the client, and verify
   the release tag, profile and package SHA-256 offered under **Firmware**.

Repeat the manual deployment after publishing, editing or removing an external
firmware release. **Refresh releases** in the client rereads the already deployed
catalog; it does not build a new one. The workflow uses its short-lived GitHub
token only during the build and keeps firmware downloads on the Pages origin.

With the owner's approval, the allowlisted client was published separately in
[rt950-web](https://github.com/amirhadzi/rt950-web) and deployed to
[GitHub Pages](https://amirhadzi.github.io/rt950-web/). The firmware repository is
now public, and its [experimental release](https://github.com/amirhadzi/rt950-community/releases/tag/v0.1.0-experimental)
contains the two verified neutral firmware profiles, their source archive,
checksums and notices. Personal images, artwork, backups and received traffic
are excluded. The older public web-repository downloads remain available for
existing links.

The public web repo uses `WEB_PAGES_ENABLED=true`, `WEB_RELEASE_CHANNEL=experimental`
and `WEB_FIRMWARE_REPOSITORY=amirhadzi/rt950-community`, with GitHub Actions as the
Pages source. The `github-pages` environment allows
branch `main` and tags `v*` as separate deployment rules. Release-triggered runs
use the tag as `GITHUB_REF` even when building default-branch client source.

GitHub Free supports Pages for public repositories; Pages from private repositories
requires an eligible paid plan. See [GitHub Pages availability](https://docs.github.com/en/pages/getting-started-with-github-pages/what-is-github-pages).

No application server subscription is needed. Hosting and Actions remain subject
to GitHub's plan, storage, usage and bandwidth limits, so this is not a promise of
unlimited free hosting. See [GitHub Pages limits](https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits).

## Verification boundary

On 2026-12-03, all 140 Node tests passed. Chromium 158 checks passed for every
tool shortcut, five Signals pages, drawing, event paging/filter/export, SSTV PNG,
generated-tone WAV, audio control exclusion, survey/export, package/backup parsing,
update gating, disconnect cleanup and all six tabs at 390 pixels. No JavaScript
errors, failed assets or external requests occurred. A real HTTP gzip regression
also verifies decoded firmware bytes and SHA-256 rather than compressed
`Content-Length`.

The build now versions the entire local asset graph with one content hash to
avoid mixing incompatible cached modules. Reload an already-open client after
deployment. The two existing hosted neutral firmware packages are unchanged.

The operator reported successful USB and Bluetooth control on 2026-12-03.
Physical browser flashing and the newly restored tools, audio and picture transfer
remain to be tested on the handset. This implementation used no physical ports
and changed no firmware, personal artwork or handset settings.

The hosting tests use synthetic bytes and simulated GitHub responses. They cover
the static-file allowlist, legal notices, missing files, existing-output
protection, link rejection, release channels, private-profile exclusion,
traversal names, hashes, declared sizes, oversized downloads and token handling
across redirects. They do not prove a physical flash, Bluetooth connection,
receive performance or battery life. Firmware evidence remains in the
[implementation verification](reception-update-verification.md) and
[handset checks](reception-update-handset.md).
