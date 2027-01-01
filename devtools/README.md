# Development tools

English · [日本語](./README-ja.md)

The `kakikake-devtools` Rust package in `devtools/` builds Kakikake, assembles and verifies release files, and runs additional tests. It has its own manifest and lockfile so development dependencies stay out of the product. Run these commands at the repository root.

```sh
cargo test --locked --manifest-path devtools/Cargo.toml
cargo run --locked --manifest-path devtools/Cargo.toml -- --help
```

Append `--help` to a subcommand to see its arguments on the current OS. See [building from source](../docs/development/build.md) for the main application and its tests.

## Build a release

A manual run of the [GitHub Actions workflow](../.github/workflows/release.yml) builds all three packages without publishing. To reproduce it locally, use the same commit, Rust version and `KAKIKAKE_RELEASE` environment variable, such as `v0.2.0-preview.1`, throughout.

1. Run the native build on each OS. Replace `TARGET` with the value below. The tool builds and tests the CLI, checks its help output and writes the executable, `build.json` and an upgrade fixture named `trial-kakikake` (with `.exe` on Windows) to `target/release-input/`.
2. Collect the results under `target/release-builds/build-TARGET/`. The fixture stays out of the release archives.
3. On Linux, install `rust-src`, fetch the locked dependencies and package the release. The build and packaging steps each require a fresh output directory. They refuse to overwrite `target/release-input/` and `target/dist/` respectively.

| Platform | `TARGET` |
| --- | --- |
| Windows x64 | `x86_64-pc-windows-msvc` |
| Ubuntu x86_64 | `x86_64-unknown-linux-gnu` |
| macOS arm64 | `aarch64-apple-darwin` |

```sh
cargo run --locked --manifest-path devtools/Cargo.toml -- build-release TARGET
```

```sh
rustup component add rust-src
cargo fetch --locked
cargo test --locked --manifest-path devtools/Cargo.toml -- --include-ignored
cargo run --locked --manifest-path devtools/Cargo.toml -- package-release
```

`--include-ignored` also exercises license collection from the product dependencies and standard library. `package-release` checks the inputs, generates three archives, two install scripts, and `SHA256SUMS`, then verifies the files on disk. Use `--inputs` and `--output` to override the directories. This command never creates a tag or publishes files.

Use `verify` to check the six downloads and `test-install` on any of the three platforms to exercise the installer in isolation. See [release verification](../docs/development/release-validation.md) for examples and the source of the expected digest.

## Test a compiled CLI

Replace `EXE` with the path to a trusted executable, such as `target/release/kakikake` or `target\release\kakikake.exe`. These tests create temporary data and local sync destinations. Git tests require a local Git installation.

```sh
cargo run --locked --manifest-path devtools/Cargo.toml -- live-packs EXE git
cargo run --locked --manifest-path devtools/Cargo.toml -- live-packs EXE gcs
cargo run --locked --manifest-path devtools/Cargo.toml -- live-packs-recovery EXE
cargo run --locked --manifest-path devtools/Cargo.toml -- live-endurance EXE --seconds 60
```

- [Sync pack tests](../docs/development/sync-packs.md) use 1,000 notes by default. Pass `--count` to change the number. The GCS and pack recovery cases use a built-in local HTTP server.
- `live-endurance` uses the specified interval to pause recording on the second device. Sync and restart take additional time.
- For [GCS sync and recovery](../docs/development/live-validation.md#回帰試験の実行), use `live-gcs EXE --server SERVER` and `live-gcs-recovery EXE --server SERVER`. Set `SERVER` to the path of a standalone `fake-gcs-server` executable. No cloud configuration is needed.

## Windows tests

Use a verified release archive for `ZIP`. Replace `ZIP_HASH` and `EXE_HASH` with the SHA-256 digests of the ZIP and its `kakikake.exe` respectively.

```powershell
cargo run --locked --manifest-path devtools/Cargo.toml -- windows-manual ZIP --sha256 ZIP_HASH
cargo run --locked --manifest-path devtools/Cargo.toml -- windows-save-contention ZIP --sha256 ZIP_HASH --no-retry
cargo run --locked --manifest-path devtools/Cargo.toml -- windows-editor ZIP --sha256 ZIP_HASH --exe-sha256 EXE_HASH
cargo run --locked --manifest-path devtools/Cargo.toml -- windows-recovery --check
cargo run --locked --manifest-path devtools/Cargo.toml -- output-interruption --check
```

`--check` inspects stop sites and expectations. See [Windows interruption and recovery tests](./windows_recovery/README.md) to build isolated copies and run 98 recovery cases and 100 output interruptions.
