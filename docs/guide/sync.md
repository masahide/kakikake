# Sync across devices

English · [日本語](./sync-ja.md)

Run `vault init` on the first device and `vault join` on each additional device. This example shares a Windows `notes` folder with a Mac or WSL.

## Sync with GitHub

We recommend a dedicated **private repository**. [Guided setup](./setup.md) checks the repository and offers to start or join a sync. For the commands below, prepare the repository first and check Git access from each device. Replace `OWNER/REPO` with your GitHub owner and repository names.

These steps transfer the sync key in a file. You can also [register and join using 1Password](./1password.md) or [save an existing sync key to 1Password](./1password.md#save-an-existing-sync-key).

### Register the first device

Registration starts sending encrypted history and creates a sync key named `notes.recovery` in your home directory. Add `--include-existing` to send files already in `notes`.

```powershell
kakikake vault init "$HOME/notes" --device Windows --git https://github.com/OWNER/REPO.git --private --key-file "$HOME/notes.recovery"
```

### Join from another device

[Copy `notes.recovery` to the other device's home directory](./notes.md#storing-keys). Make sure only you can read it. Keep the sync key off GitHub.

On a Mac, use the following command to receive the files and history. In WSL, replace `Mac` with `WSL`. Choose a new destination folder.

```sh
kakikake vault join "$HOME/notes" --device Mac --git git@github.com:OWNER/REPO.git --private --key-file "$HOME/notes.recovery"
```

#### Print a join command from a registered device

With a [development build](../development/build.md), run this on the registered device. It uses that registration's sync destination and prints one command for Windows PowerShell 7 and one for Mac or Linux (bash or zsh).

```sh
kakikake vault join-command notes --device Laptop --key-file notes.recovery
```

After copying the key file to the receiving device's home directory, open a terminal there and paste the line for that device. `notes` and `notes.recovery` are paths on that device. Use `--shell sh` or `--shell powershell` to print just the line you need. If several folders are registered, select the source with `--vault`.

For [1Password](./1password.md), supply `--op-account`, `--op-vault` and `--op-document` in place of `--key-file`. If the receiving device needs `--op-exe`, use its absolute path on that device. With `--json`, both lines are available in `join_commands`. When you select one shell, its line is in `join_command`.

## Sync automatically

Run this command on every registered device.

```sh
kakikake watch start
```

Kakikake records files when you save them in your editor. By default, it sends and receives changes about every 30 seconds. To sync immediately, run `kakikake sync` on the sending device first, then on the receiving device.

Both manual and automatic sync compress and encrypt small changes together in packs. Transfer counts, history and restores still refer to individual versions. Kakikake reads the whole pack even if only one change is in scope. It leaves out-of-scope contents out of the history database and working folder. See the [sync pack specification in Japanese](../design/sync-protocol.md#同期パック).

## Troubleshoot missing changes

Start on the device where you edited the file. Check for holds or connection errors.

```sh
kakikake status
```

| What you see | What to do next |
| --- | --- |
| Automatic recording has stopped | Run `kakikake watch start`. |
| A saved change is missing from history | Run `kakikake scan`. Compare a file with its history using `kakikake status --path test.txt`. |
| A sent change has not arrived | On the receiving device, run `kakikake sync`, then `kakikake status` to check for conflicts or holds. |
| Sync is paused | Run `kakikake sync resume`. |
| The first connection was interrupted | Check the [remote settings](./notes.md#sync-destinations). If the folder is registered, run `kakikake vault retry`. If a save to 1Password is unconfirmed, [check the result first](./1password.md#check-whether-a-save-succeeded). |

### Replacements and conflicts

Some editors, including Vim, replace a file when saving. By default, Kakikake records such a save as a change to the same document. You can keep your editor settings. This applies to text, images and PDFs. Kakikake checks the entire working folder and requires a unique original version and a unique saved file at the same relative path in the same parent folder. Identical content creates no new version.

For example, if you replace `report.pdf` each month, the old and new reports share a history and the new report syncs to your other devices. To give each month's report its own history or review it before sending, set a hold before replacing it.

#### Hold replacements for specific locations

To review every replacement of `note.md`, preview the target and use the confirmation ID from the preview in the next command.

```sh
kakikake replacement hold --path note.md --preview
kakikake replacement hold --path note.md --confirm CONFIRMATION_ID
kakikake replacement list
```

Replace `--path note.md` with `--folder notes` to cover files directly inside `notes`. Subfolders are unaffected. The setting applies only to this vault on this device. Kakikake continues to record ordinary in-place saves.

To restore the default, use `auto` for the same target and confirm with a fresh ID. Kakikake scans once using the current settings before lifting the rule. Existing holds remain, including any replacements picked up by that scan.

```sh
kakikake replacement auto --path note.md --preview
kakikake replacement auto --path note.md --confirm CONFIRMATION_ID
```

#### Review a hold or conflict

Even with default settings, Kakikake holds a replacement that predates the start of monitoring. It also holds uncertain cases, such as a gap in monitoring, a read failure or a copy of the original file under another name.

1. On the device where you edited the file, run `kakikake status --path note.md`. Read the reason and suggested next steps.
2. If `identity_unknown` offers a resolution, run the suggested command with `--preview`. Choose `--same` to continue the existing document or `--separate` to start a new one.
3. Check the target and counts. Replace `--preview` with `--confirm CONFIRMATION_ID` using the ID from the preview. This decision applies only to the current candidate.

If you edited the file independently on both devices, read both versions with `kakikake show VERSION_ID`. Follow the instructions in `status` to select the version to keep.

[Recording and sync logs](./README.md#recording-and-sync-logs) · [Choose a folder](./README.md#choose-a-folder) · [Sync scope and destinations](./notes.md#sync-destinations)
