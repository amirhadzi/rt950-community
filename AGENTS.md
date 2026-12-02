# Working on the RT-950 community overlay

Use one GitHub issue for each work item. Claim it with one accountable owner, list its acceptance checks, and link related issues. Several people can review or test the same change. The issue owner coordinates their results. The workstreams and current evidence are in [project status](docs/status.md).

Use a separate branch and worktree or a separate clone per contributor or agent. Edit the source overlay and its tests there. Build in an isolated checkout of the upstream revision pinned by this project. Keep unrelated changes in their own issues and branches. If another issue owns a file you need, agree on the dependency in the issue before editing it.

A pull request links its issue and identifies the upstream revision, relevant features and exact tests run. Include the result and scope of each hardware claim. Use synthetic samples for public reproductions. Keep actual page bodies, addresses, event fingerprints, radio backups, station-specific settings, private paths and field recordings on the operator's workstation. Public field reports can include mode, duration, counter deltas and independent match counts.

## Sharing the physical bench

Host tests, simulator runs, builds and flash dry runs can proceed concurrently in separate worktrees. Track who has the handset, serial port and reference SDR in the field-validation issue listed in [project status](docs/status.md).

1. Check the latest handoff for the devices you need. Coordinate with the current holder before opening a shared port.
2. Record the holder, devices, purpose and expected finish time in UTC. Other contributors can analyze completed captures or build offline.
3. Close device handles and record the release time, restored settings and any incomplete work.

For an operator-authorized physical flash, record the image SHA-256, its successful dry run and the install result. Routine CI ends at the dry run. Keep genuine backups off GitHub.

For changes intended for upstream, follow the upstream contribution and trademark instructions. Shared modified builds use this project's identity and acknowledge their upstream origin. See the [license](notices/LICENSE.md) and [trademark terms](notices/TRADEMARKS.md).
