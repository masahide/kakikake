# Manage keys with 1Password

English · [日本語](./1password-ja.md)

Save the Windows sync key in 1Password to join from a Mac or WSL without copying a `.recovery` file. You can also store each backup's recovery key as a separate Document item. See [supported platforms and versions](./notes.md#supported-platforms-and-versions).

If you prefer key files, use `--key-file` for [sync](./sync.md) and [backup and restore](./restore.md). The only command that combines `--key-file` and 1Password arguments is `vault key-upload`, which saves an existing key.

[Start syncing](#start-syncing) · [Save an existing sync key](#save-an-existing-sync-key) · [Back up and restore](#save-a-recovery-key-for-each-backup) · [Resume after an interruption](#check-whether-a-save-succeeded)

## Set up the 1Password CLI and find your IDs

Install the [official 1Password CLI](https://www.1password.dev/cli/get-started) on each device that saves or reads keys. Enable CLI integration in the developer settings of the desktop app. Choose a vault only you can read. Saving a key requires permission to create and read items.

Replace the IDs below with your own. Kakikake expects 26-character IDs consisting of lowercase letters and digits. Account IDs may also contain uppercase letters.

| Argument | Value | Where to find it |
| --- | --- | --- |
| `--op-account` | 1Password account ID | [`account_uuid`](https://www.1password.dev/sdks) in `op account list --format json` |
| `--op-vault` | 1Password vault ID | ID column of `op vault list --account ACCOUNT_ID` |
| `--op-document` | Document item ID to read | The ID Kakikake reports after saving. To find it later, run `op document list --account ACCOUNT_ID --vault VAULT_ID`. |

By default, Kakikake uses `op` on PATH. To choose an executable, add `--op-exe` with the absolute path to a trusted executable to the key commands below. Use the same path for `--preview` and `--confirm`.

**To use the Windows app from WSL**, follow the [official WSL instructions](https://www.1password.dev/cli/app-integration) to install the CLI on Windows. In WSL, use `op.exe` to look up the IDs. Give Kakikake the path as seen from WSL, for example `--op-exe "/mnt/c/Program Files/1Password CLI/op.exe"`.

Kakikake transfers keys directly through the standard input and output of [`op document`](https://www.1password.dev/cli/reference/management-commands/document). After saving a key, Kakikake reads it back by ID and checks that it matches. Keep the key itself out of commands and environment variables. Running `op document get` directly in a terminal can display the key.

## Start syncing

Prepare a [GitHub remote](./sync.md#sync-with-github) and replace `OWNER/REPO`. Run the following command once on the first Windows device. Add `--include-existing` to include existing files.

```powershell
kakikake vault init "$HOME/notes" --device Windows --git https://github.com/OWNER/REPO.git --private --op-account ACCOUNT_ID --op-vault VAULT_ID
```

**On another device, copy the line for your operating system from 1Password.** When `setup init`, `vault init` or `vault key-upload` saves a new GitHub sync key, Kakikake adds a Markdown note to the Kakikake Sync Document.

1. [Set up `git`, `gh` and `op`](../../README.md#requirements-on-each-device) on the joining device. Check the repository in the note and run `gh auth status --hostname github.com`. If needed, sign in with `gh auth login --hostname github.com`. For GitHub Enterprise Server use the hostname in the note.
2. Copy the `kakikake setup join` command under **Windows (PowerShell)** or **Linux / macOS (bash or zsh)**. The command uses the [Git and GitHub CLI settings on the joining device](./setup.md#choose-a-github-server).
3. Check the destination before running the command. For example, a folder registered as `C:\Users\user\my-notes` becomes `"$HOME\my-notes"` or `"$HOME/my-notes"` on the joining device. The suggested name falls back to `notes` if the original name cannot be used safely across shells. Change the destination if needed. Add `--watch` to start automatic recording.

The note contains the repository URL, folder name and IDs. It omits the key and the original absolute path. If editing the notes fails or you resume initial setup with a saved Document, Kakikake prints the join command. If the notes have no join command, paste the displayed line. It works in both shells. With `--json`, look for `join_command` when `op_note_saved` is `false`. Kakikake leaves existing items and backup keys untouched.

If the notes are empty, you can still join from another device. Run `kakikake setup`, choose **Sync with GitHub** and select the same repository and 1Password vault. Kakikake will look for the matching sync key.

To join manually, use the new sync key's **Document ID** (`op_document` with `--json`). On the Mac, specify the same account, vault and Document ID. Kakikake checks that the key matches the remote before registration.

```sh
kakikake vault join "$HOME/notes" --device Mac --git git@github.com:OWNER/REPO.git --private --op-account ACCOUNT_ID --op-vault VAULT_ID --op-document SYNC_DOCUMENT_ID
```

In WSL, replace `--device Mac` with `--device WSL`. Add `--op-exe` if you use the Windows CLI. Keep the working folder on the Linux filesystem. After registration, run [`kakikake watch start`](./sync.md#sync-automatically) on each device. Routine `watch` and `sync` operations use the local device key without contacting 1Password each time.

## Save an existing sync key

On a device that already syncs, specify the registered working folder and its matching `.recovery` file. Review the preview and use the confirmation ID it displays in the second command.

```sh
kakikake --vault "$HOME/notes" vault key-upload --key-file "$HOME/notes.recovery" --op-account ACCOUNT_ID --op-vault VAULT_ID --preview
kakikake --vault "$HOME/notes" vault key-upload --key-file "$HOME/notes.recovery" --op-account ACCOUNT_ID --op-vault VAULT_ID --confirm CONFIRMATION_ID
```

The original file and registration stay in place. You can keep using the same key. To join another device, use the returned Document ID with `vault join` as shown above.

## Save a recovery key for each backup

Finish editing and check the [destination requirements](./notes.md#backups-and-restores). This example includes history. Review the preview for missing items and confirm with the ID it displays.

```sh
kakikake scan
kakikake backup create --to "$HOME/backup" --history --op-account ACCOUNT_ID --op-vault VAULT_ID --preview
kakikake backup create --to "$HOME/backup" --history --op-account ACCOUNT_ID --op-vault VAULT_ID --confirm CONFIRMATION_ID
```

Each backup gets a new recovery key. Keep the backup ID (`backup_id`) and the **recovery key's Document ID** (`op_document`) together. Use the Document ID for verification and recovery. Choose a new folder for restored files.

```sh
kakikake backup verify --from "$HOME/backup" --op-account ACCOUNT_ID --op-vault VAULT_ID --op-document RECOVERY_DOCUMENT_ID
kakikake restore --from "$HOME/backup" --to "$HOME/restored" --op-account ACCOUNT_ID --op-vault VAULT_ID --op-document RECOVERY_DOCUMENT_ID
```

For a direct restore with `restore --from cloud`, use the **sync key's Document ID**. Direct restore supports local bare repositories and the GCS emulator. For GitHub, use `vault join`.

## Check whether a save succeeded

If authentication is canceled or the connection is interrupted, Kakikake never switches automatically to saving the key in a file. For `op_unavailable`, check the executable path, unlock the app and verify the IDs and permissions.

For `op_unconfirmed`, pause before trying to create another item. Keep your registration, keys and backups. Check 1Password for the Document first. The suffix in its title is a Kakikake identifier. Use the 1Password item ID for `--op-document`.

| Interrupted operation | How to resume |
| --- | --- |
| `vault init` | Follow the steps below on the same device. Avoid running `vault init` again. |
| `vault key-upload` | If you find `Kakikake Sync <vault_id>`, add `--op-document SYNC_DOCUMENT_ID` to both `key-upload` commands above and use a fresh confirmation ID. Kakikake compares the existing Document with the local key. |
| `backup create` | Find the backup ID in the file name `backup-<backup_id>.kk` in the destination. Look for `Kakikake Backup <backup_id>` in the vault and run `backup verify` with the recovery key's Document ID. |

Kakikake writes the backup before saving the key. If you cancel authentication, only the encrypted backup may remain. If you confirm the recovery key was never saved, that backup cannot be restored. Keep the original records, check permissions and create a fresh backup in a new folder.

### Resume initial registration

On the device where you started, search the vault for the title shown in the error, `Kakikake Sync <vault_id>`. If you lost the message, run `kakikake --vault "$HOME/notes" vault retry`. It displays the title again if the save is unconfirmed or resumes the first sync if the save was confirmed.

Use the original account and vault. If you specified an executable, add the same `--op-exe` when checking or creating the Document.

| Situation | Command |
| --- | --- |
| You found the Document | Run `kakikake --vault "$HOME/notes" vault retry --op-document SYNC_DOCUMENT_ID` to compare it with the key on the device. |
| **You confirmed the Document is missing** | Run `kakikake --vault "$HOME/notes" vault retry --op-create` to save the same key in a new Document. |
| The save was confirmed and only the first sync was interrupted | Run `kakikake --vault "$HOME/notes" vault retry` to resume sync. |
