# Requirements and limitations

English · [日本語](./notes-ja.md)

[Platforms](#supported-platforms-and-versions) · [Files](#files-kakikake-records) · [Keys](#storing-keys) · [Sync](#sync-destinations) · [Recovery](#backups-and-restores) · [Installation](#troubleshoot-installation-and-removal)

## Supported platforms and versions

The [installation instructions](../../README.md#install) target the latest stable release. Choose older versions or prereleases from the [release list](https://github.com/masahide/kakikake/releases). Open `README.md` in the archive for a link to the matching guide. Some earlier archives include only `README-ja.md`.

The early `v0.1.0-preview.1` through `preview.3` builds lack command-specific help, `watch logs`, [automatic recording and holds for replacements](./sync.md#replacements-and-conflicts), [sync packs](../design/sync-protocol.md#同期パック) and [1Password integration](./1password.md).

| Tested environment | Requirements |
| --- | --- |
| Windows x64 | Local NTFS, 64-bit Windows PowerShell 5.1 or PowerShell 7 |
| macOS 27.2 on Apple Silicon | arm64 bash or zsh, curl, tar, shasum and lsof for removal |
| WSL Ubuntu 24.04 x86_64 | Linux filesystem, glibc 2.39 or later, bash or zsh, curl, tar, sha256sum and lsof for removal |

Use fresh working and data folders for development builds. Install the same build on all devices that sync together and start with a dedicated empty remote.

## Files Kakikake records

- Use a local folder you control and keep a separate backup of your originals. Avoid links, other automatic sync services on the same folder and moving the folder after registration. In WSL, work outside `/mnt/c`.
- The maximum size is 16 MiB per file. Full-text search supports UTF-8 files with the extensions `txt md markdown mdown org rst adoc text csv tsv log json yaml yml`. You can search images and PDFs by name.
- Kakikake skips files and folders whose names start with a dot, including `.git`, `.DS_Store`, `.Spotlight-V100`, `.Trashes` and `.venv`. It also skips files whose names start or end with `~`.
- Development builds also skip `__MACOSX`, `$RECYCLE.BIN`, `System Volume Information`, `node_modules` and `__pycache__` folders, plus `Thumbs.db`, `ehthumbs.db` and `desktop.ini` at any depth. Add your own rules in [`.kakikakeignore`](./README.md#exclude-files-from-recording).
- Kakikake can record only what it reads after a save. Unsaved typing and intermediate versions between rapid saves may be missing. If a save fails, keep the editor open, stop automatic recording and save a copy under a different name.
- A new document at the same path can sync as a change to the old document. To keep their histories separate or review the change before sending, [hold replacements](./sync.md#hold-replacements-for-specific-locations) in advance.

## Storing keys

Working files are plaintext. Kakikake encrypts the contents of recorded versions and the data it syncs. It protects device keys using DPAPI on Windows and owner-only files on Mac and Linux.

- A **sync key** lets another device join. Anyone with the key can use it without a password. Keep it out of your working folder, repositories and chats.
- Transfer a `.recovery` file securely to your own device as a regular file only you can read. On Mac and Linux, use `chmod 600 "$HOME/notes.recovery"`. On Windows, copy it to a private folder.
- Each backup gets its own **recovery key**. Keep track of which backup it belongs to and store it in a separate, safe location.
- If you [manage keys with 1Password](./1password.md), choose a vault only you can read. Store the sync key and each backup's recovery key in separate Documents. Routine recording and sync use the key on your device.

## Sync destinations

- `--private` confirms that you checked the repository's visibility. It leaves the GitHub settings unchanged. Past commits can retain encrypted data. Counts and transfer times may also be visible.
- HTTPS uses Git Credential Manager by default. For SSH, register the host key and prepare an SSH key that works without a prompt. Devices can use different connection methods for the same repository. See [Git connection settings in Japanese](../design/github-storage.md#urlと認証).
- To exclude a path from the first upload, add a relative path such as `--exclude "personal"` to `vault init`. Adding an exclusion later leaves uploaded data in place. [Automatic detection of sensitive information](../design/secret-access.md) has limits.
- Run `vault init` only once. If you see `already_exists`, keep the registration and sync key. Check the registered location with `kakikake --vault "$HOME/notes" status`.

<a id="windows-でデータフォルダのパスが長すぎる場合"></a>

### Long data directory paths on Windows

The default data directory is `%LOCALAPPDATA%\Kakikake\vaults-v1`. If a new registration reports `management_path_too_long`, set `KAKIKAKE_HOME` to a short, dedicated absolute path. Aim for 166 characters or fewer. Keep using that setting after registration. Existing history and unsent changes stay in the old location, so keep the original data directory and key file.

## Backups and restores

- Use a new absolute path outside the working folder, data directory and sync destination. Exported and restored files are plaintext. To verify a backup, run `kakikake backup verify --from "$HOME/backup" --key-file "$HOME/backup.key"`.
- If Kakikake reports missing items or leaves `.Kakikake-出力未完了.txt` behind, treat the output as incomplete. After an interruption, keep the original records and recovery key and try again at a new destination.
- Removing content when pruning history is irreversible. Pruning shared history affects all devices.

## Troubleshoot installation and removal

- Check the script source against the [installation instructions](../../README.md#install). If the operating system blocks it, stop and leave protection settings in place.
- For a `curl:` error on Mac or Linux, check that the [release list](https://github.com/masahide/kakikake/releases) includes the version and script. To catch download failures in a script, run `set -o pipefail` first in bash or zsh.
- If the command is unavailable, reopen your terminal. Find the executable with `Get-Command kakikake -All` on Windows or `type -a kakikake` on Mac and Linux.
- Run the uninstaller from outside the installation folder. If an open or changed file stops removal, preserve any files you added, close the application and try again.

<a id="インストール先を変更した場合"></a>

### Custom installation directories

Setting `KAKIKAKE_INSTALL_DIR` leaves PATH unchanged. Run the executable by its absolute path and specify the same directory when uninstalling. To install in the default location too, [install](../../README.md#install) from a terminal where the variable is unset.
