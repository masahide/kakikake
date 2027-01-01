# Kakikake user guide

English · [日本語](./README-ja.md)

[Install](../../README.md#install) · [Setup and automation](./setup.md) · [Start on one device](./first-use.md) · [Sync across devices](./sync.md) · [Back up and restore](./restore.md) · [Manage keys with 1Password](./1password.md) · [Requirements and limitations](./notes.md)

## Choose a language

[Development builds](../development/build.md) support English and Japanese for help, command output, errors, confirmation previews and activity logs. Use `--lang` once, before or after the command.

```sh
kakikake --lang en --help
kakikake status --lang ja
```

To use English for the rest of your terminal session, set `KAKIKAKE_LANG`. Replace `en` with `ja` for Japanese.

| Shell | Use English | Restore automatic selection |
| --- | --- | --- |
| PowerShell | `$env:KAKIKAKE_LANG = 'en'` | `Remove-Item Env:KAKIKAKE_LANG` |
| bash or zsh | `export KAKIKAKE_LANG=en` | `unset KAKIKAKE_LANG` |

1. `--lang ja` or `--lang en` takes priority.
2. Kakikake then checks `KAKIKAKE_LANG`. If it is unset or unsupported, Kakikake uses the first nonempty value of `LC_ALL`, `LC_MESSAGES` and `LANG`, in that order. Locale names such as `ja_JP.UTF-8` and `en-US` work too.
3. If all of these are unset, Kakikake checks the Windows display language on Windows. The fallback for unknown or unsupported locales is English.

You can change languages while automatic recording is running. You can even read past activity logs in either language. Note contents, file names, device names and IDs stay the same.

With `--json`, Kakikake translates `usage`, `error.message` and suggested next steps. In scripts, use exit codes and fields such as `error.code` and `reason` to decide what to do next.

## Find an earlier version

List recent changes with the date, time, device and file name.

```sh
kakikake log
```

If you remember a phrase, you can look for it in older versions too. For example, to find notes that mentioned the north entrance, run

```sh
kakikake search "north entrance" --history
```

The 32 characters to the left of the file name are the **version ID**. Replace `VERSION_ID` below with the ID you want to read. This prints the entire version and leaves your working file unchanged.

```sh
kakikake show VERSION_ID
```

| Task | Command |
| --- | --- |
| See yesterday's changes | `kakikake log yesterday` |
| Follow one file's history | `kakikake log --file VERSION_ID` |
| Compare with the current version | `kakikake show VERSION_ID --compare current` |
| Read lines 2 through 5 | `kakikake show VERSION_ID --lines 2-5` |

## Manage automatic recording

| Task | Command |
| --- | --- |
| Start automatic recording | `kakikake watch start` |
| Check whether it is running | `kakikake watch status` |
| Stop automatic recording | `kakikake watch stop` |
| Record saved changes immediately | `kakikake scan` |

Run `kakikake watch start` again after restarting your device. If the folder has a remote, the watcher also [syncs automatically](./sync.md#sync-automatically).

### Recording and sync logs

Run `kakikake watch logs` to read the 50 most recent events. To keep watching as new events arrive, run

```sh
kakikake watch logs -f
```

Press Ctrl+C to stop following the log. Automatic recording continues. Use `-n 0 -f` to see only new events.

Changes on hold remain unsent even when Kakikake connects to the remote successfully. If you see `identity_unknown`, run `kakikake status` on the device where you edited the file and review [replacements and conflicts](./sync.md#replacements-and-conflicts). The log explains holds such as a gap in monitoring or the original file ID appearing under another name. It omits file names and contents.

## Choose a folder

In [development builds](../development/build.md), running a command in a registered folder or its subfolders selects that folder's vault automatically. Outside a registered folder, Kakikake uses the only vault if there is just one. If you have several, specify one with `--vault`.

```sh
kakikake vault list       # Folders registered on this device
kakikake vault current    # Folder selected at this location
kakikake status           # Selected folder, recording and sync status
```

An explicit `--vault` always takes priority. You can also select a specific folder in released builds.

```sh
kakikake --vault "$HOME/notes" log
```

Paths to notes are relative to the registered folder. If you run `kakikake log` in `notes/work` and Kakikake selects `notes`, you see history for all of `notes`. Use `kakikake log --path work` to limit it to `work`. Changing directories leaves a running watcher on its original folder.

## Exclude files from recording

In [development builds](../development/build.md), put a **`.kakikakeignore`** file at the root of the registered folder to exclude items from both history and sync. Create it before `vault init` or `vault join` to apply rules from the start. By default, each device manages its own rules file.

```gitignore
# Ignore folders called build at any depth
build/

# Ignore only the output folder at the root
/output/

# Keep a sample among the generated files
*.generated.json
!sample.generated.json

# Record and sync supported files in the top-level .vscode folder
!/.vscode/
```

- Use UTF-8, one rule per line, up to 256 KiB and 4,096 lines. Use `/` even on Windows. Blank lines and lines starting with `#` are skipped.
- `*` matches within a name, `**/` matches zero or more folder levels and a trailing `/` matches folders. Matching ignores ASCII letter case. Later rules take precedence. Start a rule with `!` to make an exception.
- To bring back one file with `!`, keep its parent folder visible. For example, use `/output/*` followed by `!/output/sample.md` to record just the sample.
- Kakikake ignores `.gitignore` files and nested `.kakikakeignore` files. Of the names that start with a dot, only `.vscode` folders can be included through an exception. Their contents follow the [supported format rules](./notes.md#files-kakikake-records) and regular exclusions.

Use `kakikake vault scope` to check the rule count and sync exclusions. Changes take effect on the next scan or sync, even with a running watcher. If Kakikake cannot read the rules, it stops recording and syncing. Fix the file and run `kakikake scan` to check it.

Adding an exclusion preserves history and data already sent. Removing it includes any remaining files and unsent history again. To **keep local history and exclude files only from sync**, use [`--exclude`](./notes.md#sync-destinations).

Kakikake skips ignored folders when checking for replacements. If you move a document into one and put a different document in its old location, [hold replacements](./sync.md#hold-replacements-for-specific-locations) first to keep their histories separate.

### Share the rules file

To sync `.kakikakeignore` itself, enable it on both the sending and receiving devices. Pass `--sync-ignore` to `vault init` or `setup init` on the first device and to `vault join` or `setup join` when joining. On a registered device, run `kakikake vault scope --sync-ignore --preview`, then replace `--preview` with `--confirm <confirmation-id>`. Use `--sync-ignore=false` to turn it off.

When registering a folder with an existing `.kakikakeignore` to share, also pass `--include-existing`. When joining with an empty folder and `--sync-ignore`, Kakikake receives the shared rules file first and applies it to the remaining files during the same `join`. If devices manage their own rules, place `!/.vscode/` in the local `.kakikakeignore` before joining to receive `.vscode` on the first sync. Use a compatible build on every device that shares the sync destination.

[Troubleshoot missing changes](./sync.md#troubleshoot-missing-changes) · [Uninstall](../../README.md#uninstall)
