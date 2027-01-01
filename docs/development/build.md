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

Use the standard Markdown filename for English and append `-ja` before `.md` for Japanese. Link the two pages at the top. Run `cargo test --locked` for the CLI and `cargo test --locked --manifest-path devtools/Cargo.toml` for guide and packaging checks.

## Package a release with GitHub Actions

### Publish a release or prerelease

1. Check **Build and test** on the pull request for Windows x64, Apple Silicon Mac and Linux x86_64. Merge the reviewed changes into `main`. Merging does not publish.
2. Open [Publish in Actions](https://github.com/masahide/kakikake/actions/workflows/publish.yml), select **Run workflow**, choose `main` and enter a new version such as `v1.2.3`. Use a suffix such as `v1.2.3-preview.1` for a prerelease.

You can also do step 2 with GitHub CLI using the same [Publish workflow](../../.github/workflows/publish.yml).

```sh
gh workflow run publish.yml --ref main -f version=v1.2.3
```

The workflow builds the selected commit and exercises installation, upgrade and removal on all three platforms. After the checks pass it creates the tag and attaches three archives, `install.ps1`, `install.sh` and `SHA256SUMS` to a draft. The [publisher](../../.github/scripts/publish.py) rechecks the tag and each asset digest before publishing and links the result in the run summary. Only a newer stable release updates `latest`.

The workflow trims surrounding whitespace from the version. To correct the version, start a new run with **Run workflow**. **Re-run failed jobs** keeps the original inputs.

After a network interruption, choose **Re-run failed jobs** on the same run. Existing assets are reused only if their hashes match. A moved tag or conflicting asset stops publication. Publish corrections under a new version.

### Test without publishing

Run [Build and test](https://github.com/masahide/kakikake/actions/workflows/release.yml) manually with a branch and version. It runs the same checks without creating tags or releases. Download `kakikake-<version>` from **Artifacts** for seven days. Use the [offline installation test](./release-validation.md) for unpublished versions.

## Development tools and additional tests

The [`kakikake-devtools` package](../../devtools/README.md) builds the CLI, assembles and verifies release files, and runs additional tests. It has its own `Cargo.toml` and `Cargo.lock`.

- The [workflow](../../.github/workflows/release.yml) tests the tools and [builds the CLI](../../devtools/src/release/build.rs) on each OS, then [packages all three builds](../../devtools/src/release/mod.rs) on Linux.
- [Release verification](./release-validation.md) checks the six downloaded files and tests installation on each platform.
- [Local GCS tests in Japanese](./live-validation.md#回帰試験の実行) use `live-gcs`, `live-gcs-recovery` and `fake-gcs-server`.
