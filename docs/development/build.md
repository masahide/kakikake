# Build from source

English · [日本語](./build-ja.md)

Run this command at the repository root. For a first build, start with the [Rust development environment](#rust-development-environment).

```sh
cargo build --release --locked
```

Use `.\target\release\kakikake.exe` on Windows or `./target/release/kakikake` on Mac and Linux in place of `kakikake` in the [user guide](../guide/README.md).

## Rust development environment

On Windows x64, install [Visual Studio C++ Build Tools and the Windows SDK](https://rust-lang.github.io/rustup/installation/windows.html) and [rustup](https://rust-lang.org/tools/install/). At the repository root, [`rust-toolchain.toml`](../../rust-toolchain.toml) selects stable Rust and the required components. VS Code users can use [rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer).

```powershell
cargo build --locked
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --locked
```

If PowerShell cannot find `cargo` immediately after installing rustup, reopen PowerShell or replace `cargo` above with `& "$HOME\.cargo\bin\cargo.exe"`.

The [library](../../src/lib.rs) and [CLI](../../src/main.rs) tests use synthetic notes and require no cloud credentials. The full Windows suite requires Git for Windows, a temporary directory on local NTFS, named pipes and loopback networking.

### Test 1Password integration

Run `cargo test --locked --test live op::` to exercise the [sync and recovery key tests](../../tests/live/op.rs). Each test creates a temporary local directory, uses `rustc` to build a [mock CLI](../../tests/fixtures/op.rs) and selects it with `--op-exe`. Documents stay in the test process's memory. You can run the tests without installing or signing into 1Password.

Previous checks on Windows, Ubuntu in WSL and Apple Silicon Macs covered initial registration, joining, uploading an existing sync key, backup, recovery and resuming after a lost response. Additional tests copied a test remote from Windows to WSL and Mac. Both joined through the mock CLI without a `.recovery` file and verified the vault ID and notes. WSL invoked the Windows mock `op.exe`. These tests used no live 1Password service.

### Update the CLI and its translations

Keep English and Japanese messages together in [`src/cli/i18n/`](../../src/cli/i18n/). The `messages!` macro requires both translations and checks named placeholders at compile time. Keep user data and identifiers separate from the translated text. Update [command help](../../src/live/help/) in both languages. The overview files [`help.txt`](../../src/live/help.txt) and [`help-ja.txt`](../../src/live/help-ja.txt) also supply the two guides bundled with each release.

Use the standard Markdown filename for English and append `-ja` before `.md` for Japanese. Link the two pages at the top. Run `cargo test --locked` for the CLI and `cargo test --locked --manifest-path probes/Cargo.toml` for guide and packaging checks.

## Package a release with GitHub Actions

[Build and release](https://github.com/masahide/kakikake/actions/workflows/release.yml) builds and tests on Windows x64, Apple Silicon Mac and Linux x86_64. Once all three succeed, the workflow creates and [verifies](./release-validation.md) eight files consisting of three archives, four install and uninstall scripts, and `SHA256SUMS`.

### Publish by pushing a tag

Before a stable release, verify the preceding stable distribution and add its row to `probes/src/release/previous.txt` if missing. Columns are the tag followed by lowercase SHA-256 digests of the Windows executable, notices, Japanese guide, English guide (`-` if absent), Linux archive and executable, then Mac archive and executable. All four generated scripts use this list to verify earlier installations.

Create a new tag on the commit to publish and push the tag. For example, to release `v0.2.0` from the current commit, run

```sh
git tag v0.2.0
git push origin refs/tags/v0.2.0
```

Once verification succeeds, the workflow attaches the eight files to a [GitHub Release](https://github.com/masahide/kakikake/releases) with the same tag. Publication stops if the tag changes during the build.

- A stable version such as `v0.2.0` updates the `latest` release used in the [installation instructions](../../README.md#install) if it is the first stable version or newer than the current one.
- A tag with a hyphen and a suffix, such as `v0.2.0-preview.1`, creates a prerelease and leaves `latest` unchanged.

### Test without publishing

Choose **Run workflow** and specify the branch and version. Manual runs create no tag or release. Download `kakikake-<version>` from **Artifacts** within seven days. The archive URLs in generated installers become available when that version is published.

## Packaging tools and additional tests

The [Rust release tools and CLI tests](../../probes/README.md) have their own `Cargo.toml` and `Cargo.lock`, separate from the application.

- The [workflow](../../.github/workflows/release.yml) tests the tools and [builds the CLI](../../probes/src/release/build.rs) on each OS, then [packages all three builds](../../probes/src/release/mod.rs) on Linux.
- [Release verification](./release-validation.md) checks the eight downloaded files and tests installation on each platform.
- [Local GCS tests in Japanese](./live-validation.md#回帰試験の実行) use `live-gcs`, `live-gcs-recovery` and `fake-gcs-server`.
