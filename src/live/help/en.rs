pub(super) const SETUP: &str = r#"Kakikake  Guided setup

  kakikake setup                         Open the interactive wizard
  kakikake setup init <folder>           Record locally or start a sync
  kakikake setup join <folder>           Join an existing sync
  kakikake setup status <folder>         Check registration and watch status
  kakikake setup resume <folder>         Check the saved key and resume
  kakikake setup doctor                  Check Git, gh and 1Password CLI
  kakikake setup reset <folder> --dry-run
  kakikake setup reset <folder> --vault-id <id> --yes

Use --non-interactive --json for automation. --dry-run previews an operation.
--yes skips the final confirmation. Reset archives local registration and history.

Choose Sync with GitHub to check the repository and start or join a sync.
For existing files or history, unattended init requires --yes to add a branch.
If kakikake-v1 exists, use join with the original sync key.

  kakikake setup init notes --github https://github.com/OWNER/REPO --create-private-repo --1password --include-existing --watch
  kakikake setup join notes --github https://github.com/OWNER/REPO --1password --watch

Use --device <name> to override the device label. GitHub setup normally uses git and gh.
Sign in on each device with gh auth login --hostname github.com or substitute
your server's hostname. --1password requires op.
For an existing sync you have verified is private, join --git-only --private
uses Git without GitHub CLI checks. Supply the clone URL with --github.
Git uses this device's settings. Use --ssh to request an SSH URL or
--git <absolute-bare-path> for local Git.
Choose --key-file <path> or --1password. Override discovery with --op-account <id>,
--op-vault-name <name> or --op-vault <id>, --op-document <id> (join/resume), and
--op-exe <absolute-path>. Resume checks existing Documents first. Only use
resume --op-create after confirming the Document is absent.
"#;

pub(super) const VAULT: &str = r#"Kakikake  Register and manage working folders

  kakikake vault list     List the folders registered on this device
  kakikake vault current  Show the selected folder

Use --vault <registered-folder> to select a folder explicitly. Otherwise Kakikake
checks the current directory and its parents. Outside a registered folder, the
only registered vault is selected automatically. If there are several, choose one.
Note paths are relative to the registered folder.

  kakikake vault init <folder> --device <name> [--default <relative-path>]
  kakikake vault init <folder> --device <name> --git <GitHub-URL> --private --key-file <new-sync-key-file>
  kakikake vault join <folder> --device <name> --git <same-URL> --private --key-file <sync-key-file>
  kakikake vault join-command <folder> --device <name> --key-file <sync-key-file> [--shell sh|powershell]
  kakikake vault retry  Resume interrupted setup

Run init on the first device. Add --include-existing to record existing files
and --exclude <relative-path> to keep a path out of sync. Use join on other devices.
On a registered device, join-command uses the registered GitHub or GCS
destination and prints one line per shell. The folder and key-file path are
for the receiving device. To print only one line, use --shell sh for bash or
zsh, or --shell powershell for PowerShell 7.
To skip both recording and sync, put patterns such as build/ or *.generated.json
in .kakikakeignore at the root of the folder, one per line in UTF-8.
Use !/.vscode/ to include the .vscode folder at the root. To share the rules file
itself, pass --sync-ignore to vault or setup init/join on each participating device.

For GitHub, we recommend a dedicated private repository. Check its visibility
before passing --private. This flag is your confirmation. Earlier Git commits
retain encrypted data. If you append #trial-<32-lowercase-hex-digits> to the URL
for a trial, use the same suffix when joining. For a local bare Git repository,
use an absolute path. For GCS, use --gcs gs://bucket/prefix.

Managing the sync key with 1Password
  kakikake vault init <folder> --device <name> --git <GitHub-URL> --private --op-account <account-id> --op-vault <vault-id>
  kakikake vault join <folder> --device <name> --git <same-URL> --private --op-account <account-id> --op-vault <vault-id> --op-document <sync-key-document-id>
  join-command also accepts --op-account, --op-vault and --op-document in place of --key-file.
  kakikake --vault <registered-folder> vault key-upload --key-file <existing-sync-key> --op-account <account-id> --op-vault <vault-id> --preview

init saves the key in a new Document and reads it back before syncing.
Use the displayed Document ID when joining. key-upload keeps the original key
file. Replace --preview with --confirm <confirmation-id> to confirm.
1Password IDs consist of 26 lowercase letters and digits. Account IDs may
also contain uppercase letters. Use op on PATH or specify --op-exe <absolute-path>.
You can also use the Windows op.exe from WSL.

If you cannot confirm a save, look for Kakikake Sync <vault_id> in the selected vault.
  After init, verify an existing Document with kakikake --vault <folder> vault retry --op-document <document-id>
  Only if you confirm no Document exists, save the same key with kakikake --vault <folder> vault retry --op-create
  After key-upload, add --op-document <document-id>, preview again and confirm to verify it.
If the save was confirmed and only the first sync was interrupted, run vault retry without options.

Use local NTFS on Windows, the Linux filesystem in WSL and a dedicated local folder
on macOS. Working files are plaintext. The contents of recorded versions and
uploads are encrypted. Keep the sync key outside the working folder.
On Ubuntu and macOS the device key is in an owner-only file without OS encryption.

  kakikake vault scope [--default <relative-path>] [--exclude <relative-path>] [--include <relative-path>]
  kakikake vault scope --sync-ignore[=false] --preview  Change whether .kakikakeignore syncs
  kakikake vault scope --send-current <version-id> --preview  Queue only the current version of a previously excluded file
  kakikake vault export --to <new-folder> [--history] [--deleted] --preview  Export plaintext files
  kakikake vault purge --file <version-id> --preview  Stop distribution without erasing all copies
  kakikake vault prune [--text-days 180] [--attachment-days 30] [--shared] --preview

Review changes with --preview. Keep all other options the same and replace
--preview with --confirm <confirmation-id>. Pruning synced history requires
--shared and a compatible version on every device. You cannot recover pruned
contents from history. If the remote catalog changes, run sync and repeat
--shared --preview with the same retention periods. Working files, older remote
generations and backups remain. See kakikake restore --help for destination rules.
"#;

pub(super) const WATCH: &str = r#"Kakikake  Automatic recording and sync

  kakikake watch start          Start in the background
  kakikake watch status         Check whether automatic recording is running
  kakikake watch stop           Stop automatic recording
  kakikake watch                Run in this terminal
  kakikake watch logs           Show the last 50 activity entries on this device
  kakikake watch logs -f        Follow new entries. Ctrl+C stops viewing only
  kakikake watch logs -n 0 -f   Show only new entries

To select a folder, run kakikake --vault <folder> watch logs -f.
Use -n or --lines to choose the number of entries (0–10000). Combine -f or
--follow with --json for one JSON object per line. Set the scan and sync
intervals at startup with --interval-ms 15000 and --sync-interval-secs 30.
Use kakikake status for sync holds and kakikake log for file history.
"#;

pub(super) const REPLACEMENT: &str = r#"Kakikake  Handle replacement saves by editors such as Vim

By default, replacing a file at the same relative path in the same parent
folder counts as editing the same document. This applies to text, images and
PDFs. Unchanged content does not create another version.
A different document saved under the same name may also sync as an edit.
Where documents are frequently swapped, set hold before replacing a file.
Use auto to restore the default behavior.

  kakikake replacement hold --path note.md --preview
  kakikake replacement hold --folder notes --preview
  kakikake replacement list
  kakikake replacement auto --path note.md --preview
  kakikake replacement auto --folder notes --preview

--path applies to one file. --folder applies only to files directly in that
folder. These settings affect this vault on this device only.
Check the target, then replace --preview with --confirm <confirmation-id>.
Existing holds remain. Even in auto mode, replacements may be held if they
occur before monitoring starts, after a gap in monitoring or during a name conflict.
Run kakikake status --path note.md for the reason and next steps.
"#;

pub(super) const SYNC: &str = r#"Kakikake  Sync and resolve holds

  kakikake sync          Sync now
  kakikake sync pause    Pause sync
  kakikake sync resume   Resume sync
  kakikake status        Review holds
  kakikake sync resolve <hold-id> (--use <version-id> | --stdin | --keep-local | --same | --separate | --delete) --preview
  kakikake sync resolve <hold-id> --as <unused-relative-path> --preview  Save under a new name when a path is occupied
  kakikake sync resolve <hold-id> --cancel --preview  Cancel an incomplete write if the file is absent

For a same-name replacement, use --same to continue the document or --separate
to start a different one. This decision applies to this candidate only.
See kakikake replacement --help to hold future replacement saves for review.
Unix file locks are advisory. Avoid appending or syncing while another app is saving.
For images and PDFs, only names and some plaintext can be checked. Text inside
images and compressed contents cannot be read.

  kakikake sync resolve <quarantine-id> --preview | --defer
  kakikake sync resolve <quarantine-id> (--rescue <new-folder> | --release <rescue-folder> | --discard) --preview

Rescued files are plaintext. End quarantine only after all files match.
Discarding also loses hidden records under the selected quarantine ID.
Review the preview and replace --preview with --confirm <confirmation-id>,
keeping all other options unchanged. Pruning history, releasing or discarding
quarantined data and renaming files after distribution stops require compatible versions.
"#;

pub(super) const SCAN: &str = r#"Kakikake  Record saved changes now

  kakikake scan
  kakikake --vault <folder> scan

Wait for your editor to finish saving. Run kakikake log to see recorded versions.
Run kakikake vault --help for recording rules.
Use kakikake watch start for automatic recording and kakikake sync to sync now.
"#;

pub(super) const STATUS: &str = r#"Kakikake  Recording and sync status

  kakikake status                         Review recorded state and holds
  kakikake status --path <relative-path>   Compare the working file with history
  kakikake status <version-id>             Check a specific version

Kakikake automatically selects a registered folder when you are in it or one
of its subfolders. To choose explicitly, run kakikake --vault <folder> status.
Run kakikake watch status to check automatic recording.
"#;

pub(super) const LOG: &str = r#"Kakikake  File history

  kakikake log [today | yesterday | YYYY-MM-DD | --last-active-day]
               [--path <folder>] [--file <version-id>] [--device <name>]
               [--before <version-id>] [--limit <count>] [--cursor <cursor>]

Shows the 20 most recent changes by default. --last-active-day selects the
most recent day before today with recorded changes. For the next page, pass
next_cursor from --json to --cursor with the same filters.
Use kakikake show <version-id> to read a version and kakikake watch logs to
view automatic recording activity.
"#;

pub(super) const SEARCH: &str = r#"Kakikake  Search recorded notes

  kakikake search <term>... [--history] [--deleted] [--path <folder>]
                  [--limit <count>] [--cursor <cursor>]

Use --history to include past versions and --deleted to include deleted files.
For the next page, pass next_cursor from --json to --cursor with the same filters.
"#;

pub(super) const SHOW: &str = r#"Kakikake  Open a recorded version

  kakikake show <version-id>...                      Show one or more versions
  kakikake show <version-id> --lines 2-5              Show lines 2 through 5
  kakikake show <version-id> --compare current        Compare with the current version
  kakikake show <version-id> --compare <other-id>     Compare with another version

Find version IDs with kakikake log or kakikake search.
"#;

pub(super) const ADD: &str = r#"Kakikake  Write to the working folder

  kakikake add --new <relative-path> <text>
  kakikake add --to <version-id> --stdin [--request-id <id>]
  kakikake add --to <version-id> --stdin --preview
  kakikake add --to <version-id> --stdin --confirm <confirmation-id> --request-id <id>

--stdin reads text from standard input. On Unix, avoid appending while
another application is saving the file.
"#;

pub(super) const BACKUP: &str = r#"Kakikake  Encrypted backups

  kakikake backup create --to <new-folder> --key-file <new-recovery-key-file> [--history] [--deleted] --preview
  kakikake backup verify --from <backup> --key-file <recovery-key-file>

Managing recovery keys with 1Password
  kakikake backup create --to <new-folder> --op-account <account-id> --op-vault <vault-id> [--history] [--deleted] --preview
  kakikake backup verify --from <backup> --op-account <account-id> --op-vault <vault-id> --op-document <recovery-key-document-id>

Each backup gets a new recovery key. Keep the displayed Document ID with the
corresponding backup. If you cannot confirm the save, avoid creating another
copy. Find Kakikake Backup <backup_id> in your vault and run backup verify
with its Document ID. Use --op-exe <absolute-path> to override op on PATH.

After saving, run scan. Choose a new absolute path outside the working folder,
data directory and sync destination. --history includes the history of normally
deleted files. Review the preview, then replace --preview with --confirm
<confirmation-id>, keeping the other options unchanged. After creation,
run backup verify with the same recovery key. See kakikake restore --help.
"#;

pub(super) const RESTORE: &str = r#"Kakikake  Restore from history or a backup

  kakikake restore <version-id> --to <new-file>
  kakikake restore --from <backup> --key-file <recovery-key-file> --to <new-folder>
  kakikake restore --from <backup> --op-account <account-id> --op-vault <vault-id> --op-document <recovery-key-document-id> --to <new-folder>
  kakikake restore --from cloud --git <absolute-path-to-local-bare-repository> --key-file <sync-key-file> --to <new-folder> [--history] [--deleted]
  kakikake vault export --to <new-folder> [--history] [--deleted] --preview

Restoring from a sync destination supports only a local bare Git repository
or --gcs <URI> --gcs-emulator 127.0.0.1:<port>. With --from cloud, you may use
--op-account <account-id> --op-vault <vault-id> --op-document <sync-key-document-id>
in place of --key-file <sync-key-file>. Use --op-exe <absolute-path> to override op on PATH.

Choose a new absolute path outside the working folder, data directory and
sync destination. Existing folders cannot be used, even if empty.
Only recorded versions are available. Run scan after saving and check complete
and omissions in the JSON output. Use --deleted to export deleted files too.
If .Kakikake-出力未完了.txt remains, the output is incomplete. Keep the original
files and retry in a new location. Interrupting a restore on Unix may leave
partially written files.
"#;
