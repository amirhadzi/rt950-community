# Contributing

For installation and operation, start with [Getting started](docs/getting-started.md)
and the [web flasher guide](docs/web-flasher.md).

## Report a bug

Include the firmware build ID and profile, client version if relevant, browser
and operating system, connection type, steps to reproduce, expected result and
actual result. Include the failed stage and exact error for an update problem.
Use synthetic examples or aggregate measurements.

Do not attach radio backups, LINK PINs, real message bodies, addresses, location
logs, field recordings or personal assets. Put these files under `private/` on
your workstation. Ignore rules are a convenience, not a privacy check: arbitrary
JSON, PNG, JSONL and log files elsewhere can still be committed.

For a security concern, use GitHub's private **Report a vulnerability** option if
it is available. Otherwise request a private reporting contact without including
the vulnerability details or sensitive data in a public issue.

## Make a change

1. Open or claim one issue with a clear result and acceptance checks. Link related
   work. Agree file ownership when more than one contributor is involved.
2. Use a separate branch and worktree. Read [AGENTS.md](AGENTS.md) and keep changes
   in the source overlay, companion or web client that owns them.
3. Use the upstream revision pinned by this repository. Do not commit the
   generated `.work/` checkout, build output or private operator inputs.
4. Run checks relevant to the change and include their commands and results in
   the pull request. Firmware changes need the selected profile's build,
   flash/stack checks, package validation and flash dry run. Web changes use
   `node --test web/test/*.test.mjs` and the static build; browser changes also
   need the relevant browser checks.
5. Review `git diff --cached` before committing. Check filenames and contents for
   personal data, credentials and assets you cannot distribute.

Host checks need no radio. Arrange ownership before opening a shared serial port
or using the reference receiver. A physical flash needs the operator's permission,
the image hash, a successful dry run and a recorded outcome. See
[the hardware-sharing procedure](AGENTS.md#sharing-the-physical-bench).

Separate simulated results, short handset checks and independently matched live
decodes in reports. A sync/header count is not a complete decoded message.
Preserve the limitations in [project status](docs/status.md).

## Licence and assets

Keep the upstream [licence](notices/LICENSE.md), required notice,
[third-party notices](notices/THIRD-PARTY-LICENSES.md) and
[branding terms](notices/TRADEMARKS.md). The project is noncommercial community
source. Do not describe it as unrestricted or remove the upstream attribution.

The public game fixture is original. Keep WAD files and imported game packs in
`private/`; do not include them in source, screenshots, test fixtures or release
archives. Personal radio builds and artwork remain local.
