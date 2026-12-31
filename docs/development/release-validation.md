# Verify release files

English · [日本語](./release-validation-ja.md)

Once the [GitHub Actions build](./build.md#package-a-release-with-github-actions) finishes, check the commit and version. Download `kakikake-<version>` from Artifacts and extract it into an empty folder. After publication you can also download just the eight files below from the matching tag on [GitHub Releases](https://github.com/masahide/kakikake/releases).

## Verify the downloads

Use Python 3.13 at the repository root of the matching commit. Replace `VERSION` with the tag or the version used for the manual run, `DIR` with the folder containing the eight files and `HASH` with the SHA-256 digest of `SHA256SUMS` in the Actions run summary.

```sh
python probes/release_assets.py --version VERSION --verify-dir DIR --manifest-sha256 HASH
```

The [verifier](../../probes/release_assets.py) checks three archives, four install and uninstall scripts, and `SHA256SUMS`. It checks the target platform of each binary, both guides (`README.md` and `README-ja.md`), license notices, and the file names and hashes referenced by the scripts. It never executes the downloaded code.

## Test installation and removal

Use the verified files to test repeat installations, PATH setup and removal, and preservation of user-modified files in a temporary folder on each OS. These tests simulate downloads with local archives.

On [Windows](../../probes/windows_install.ps1), open a new PowerShell session at the repository root and run

```powershell
.\probes\windows_install.ps1 -Version VERSION -ReleaseDir DIR -ManifestSha256 HASH
```

On [macOS and Linux](../../probes/unix_install.py), run

```sh
python3 -I -B probes/unix_install.py --version VERSION --release-dir DIR --manifest-sha256 HASH
```
