# Verify release files

English · [日本語](./release-validation-ja.md)

Once the [GitHub Actions build](./build.md#package-a-release-with-github-actions) finishes, check the commit and version. Download `kakikake-<version>` from Artifacts and extract it into an empty folder. After publication you can also download just the six files below from the matching tag on [GitHub Releases](https://github.com/masahide/kakikake/releases).

## Verify the downloads

Run the [Rust tools](../../devtools/README.md) at the repository root of the matching commit. Replace `VERSION` with the tag or the version used for the manual run, `DIR` with the folder containing the six files and `HASH` with the SHA-256 digest of `SHA256SUMS` in the Actions run summary.

```sh
cargo run --locked --manifest-path devtools/Cargo.toml -- verify --version VERSION --verify-dir DIR --manifest-sha256 HASH
```

The [verifier](../../devtools/src/release/mod.rs) checks three archives, two install scripts, and `SHA256SUMS`. It checks the target platform of each binary, both guides (`README.md` and `README-ja.md`), license notices, and the file names and hashes referenced by the scripts. It never executes the downloaded code.

## Test installation and removal

On each supported OS, run the [installation check](../../devtools/src/install.rs) from the matching commit. It uses an isolated home and local archives to test installation, repeated installs, refusal without confirmation, background watch shutdown and retained paths. Windows exercises both Windows PowerShell 5.1 and PowerShell 7.

```sh
cargo run --locked --manifest-path devtools/Cargo.toml -- test-install --version VERSION --verify-dir DIR --manifest-sha256 HASH
```

CI also passes a local test build from the same commit as `--baseline` to check upgrades, preserved watch settings and download failures. To do the same locally, append `--baseline target/release-input/trial-kakikake` (add `.exe` on Windows).
