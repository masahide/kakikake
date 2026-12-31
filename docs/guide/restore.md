# Back up and restore

English · [日本語](./restore-ja.md)

## Recover an earlier version to a separate file

Replace `VERSION_ID` with the [version ID from your history](./README.md#find-an-earlier-version). Choose a destination name that is still available.

```sh
kakikake restore VERSION_ID --to "$HOME/previous.txt"
```

## Make an encrypted backup

These steps store the recovery key in a file. To store it in 1Password, see [Save a recovery key for each backup](./1password.md#save-a-recovery-key-for-each-backup).

Finish editing, save your files and run `kakikake scan` to record the latest changes. Preview what the backup will contain, including history, and where it will go.

```sh
kakikake backup create --to "$HOME/backup" --key-file "$HOME/backup.key" --history --preview
```

Check that everything you need is included and the destinations are correct. Run the same command with `--confirm CONFIRMATION_ID` in place of `--preview`. Use the confirmation ID from the preview.

You need both the backup (`backup`) and the recovery key (`backup.key`) to recover these files. [Store them separately](./notes.md#storing-keys).

## Restore a backup

Specify the backup and its matching recovery key. If the key is in 1Password, use the [corresponding Document ID](./1password.md#save-a-recovery-key-for-each-backup). Kakikake writes the files to `restored` and leaves your working folder unchanged.

```sh
kakikake restore --from "$HOME/backup" --key-file "$HOME/backup.key" --to "$HOME/restored"
```

## Export plaintext files

Preview an unencrypted export of the current files. Add `--history` to include earlier versions.

```sh
kakikake vault export --to "$HOME/export" --preview
```

To write the files, replace `--preview` with `--confirm CONFIRMATION_ID` as you did for the backup.

[Destinations and interrupted operations](./notes.md#backups-and-restores) · [User guide](./README.md)
