# Development

English · [日本語](./README-ja.md)

[Build from source](./build.md) · [Package a release with GitHub Actions](./build.md#package-a-release-with-github-actions) · [Verify release files](./release-validation.md) · [Reproduce tests](#reproduce-tests)

See [results and open questions by version](./current-iteration.md) for the platforms covered. Historical reports and trial scripts are in Japanese. Their commands and conditions reflect the builds tested at the time. For current instructions, see the [user guide](../guide/README.md).

## Platform tests and distribution

| Report | What the tests cover |
| --- | --- |
| [Early builds](./live-validation.md) | Saving on Windows, checking history and syncing to another environment |
| [M3](./live-maintenance-validation.md) | Sync, recovery, quarantine, history pruning across Windows, WSL Ubuntu and Mac, and conflicting saves during automatic recording on Windows |
| [Windows M4](./live-windows-watch-validation.md) | Retests of M3 save conflicts and replacements, continued recording and restarts |
| [Release verification](./release-validation.md) | Checking GitHub Actions artifacts, installation and removal |
| [Sync pack comparison](./sync-packs.md) | Transfer sizes for 1,000 changes, GCS requests, reading a single change and retrying failures |

## Reproduce tests

- [Recover an overwritten line](./trials/history.md) checks importing existing files and searching history on each platform.
- [Registration, editing and Git sync on Windows](./trials/windows-vault.md) includes an example of preparing a folder to receive the sync key on a second device.
- Test archives include the applicable instructions for [automatic recording on Windows](./trials/windows-watch.md), [recovery and history pruning on Windows](./trials/windows-maintenance.md) or [recording and sync on Ubuntu and macOS](./trials/unix.md).

## Prototypes and research

- [Feasibility tests](./verification.md) describe the early Python prototype and link to its code.
- [Reading prototypes](./r1-r4.md) document early history, search and text retrieval tests.
- [Product comparisons](./memory-product-comparison.md) and [task resumption experiments](./resumption-experiments.md) examine the effort involved in finding an earlier line and picking up a task again.

[Documentation](../README.md) · [Design](../design/README.md) · [Historical records](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/README.md)
