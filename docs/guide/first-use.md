# Record changes on this device

English · [日本語](./first-use-ja.md)

Once you [install Kakikake](../../README.md#install), choose a folder for your notes. If you plan to [sync across devices](./sync.md), follow the registration steps in the sync guide instead.

## Register a folder

Run one of the following commands once. `$HOME` is your home directory. `PC` is the name that will appear in the history for this device.

**To start with a new folder**, create and register `notes`.

```sh
kakikake vault init "$HOME/notes" --device PC
```

**To start with existing files**, replace `notes-copy` with the name of your folder. `--include-existing` records an initial version of each [supported file](./notes.md#files-kakikake-records).

```sh
kakikake vault init "$HOME/notes-copy" --device PC --include-existing
```

## Start automatic recording

```sh
kakikake watch start
```

Save a note in the registered folder using your usual editor. Run `kakikake log` to see the file and what changed.

[Read your history](./README.md#find-an-earlier-version) · [Stop automatic recording](./README.md#manage-automatic-recording) · [Use multiple folders](./README.md#choose-a-folder)
