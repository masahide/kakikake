# Kakikake

English · [日本語](./README-ja.md)

Kakikake records the notes you save in your usual editor. Search for a line you overwrote, open an earlier version, or sync encrypted history across Windows, Mac and Linux.

<a id="インストール"></a>

## Install

**Use the same command for a first install and every upgrade.** It installs the [latest stable release](https://github.com/masahide/kakikake/releases/latest) for your user account. To try an unreleased feature, [build from source](./docs/development/build.md).

**Windows x64** · PowerShell

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/latest/download/install.ps1 | iex
```

**Apple Silicon Mac and Linux x86_64** · bash or zsh

```sh
curl -fsSL https://github.com/masahide/kakikake/releases/latest/download/install.sh | sh
```

The installer writes one file at `%USERPROFILE%\.local\bin\kakikake.exe` on Windows or `$HOME/.local/bin/kakikake` on Mac and Linux. It leaves PATH and shell startup files alone. If the command isn't found, use the printed absolute path or add the displayed directory to PATH once.

## Upgrade

Rerun the install command above. Check the version with `kakikake --version`. Running it again with the same binary leaves everything in place.

For an update, the installer downloads and verifies the new binary before pausing only the background watchers started from this installation. It replaces the binary and resumes those watchers with their original folders and intervals. Stop any foreground `watch run` first. If you use `KAKIKAKE_HOME`, keep it set for upgrades and removal.

## Choose a language

In [development builds](./docs/development/build.md), run `kakikake --lang en --help` for English or `kakikake --lang ja --help` for Japanese. Set [`KAKIKAKE_LANG`](./docs/guide/README.md#choose-a-language) to keep using your preferred language.

<a id="初めての方へ"></a>

## Get started

Run setup in the folder where you keep the files you want to record. At the folder prompt, press Enter to use that folder or Ctrl+U to clear the default and enter another path.

```sh
kakikake setup
```

See [Setup and automation](./docs/guide/setup.md) for GitHub, 1Password, resuming setup and commands for AI agents.

- [Record changes on this device](./docs/guide/first-use.md)
- [Sync across devices with GitHub](./docs/guide/sync.md)

[Search and read history](./docs/guide/README.md#find-an-earlier-version) · [Back up and restore](./docs/guide/restore.md) · [System requirements and limitations](./docs/guide/notes.md)

<a id="アンインストール"></a>

## Uninstall

```sh
kakikake uninstall
```

Check the binary path and the number of background watchers to stop. Enter `y` to continue or press Enter to cancel. This works offline.

Only the binary is removed. Kakikake keeps your notes, history, settings and keys, and prints the absolute paths it could verify. On Windows it also lists the temporary file awaiting deletion after exit.

Use `kakikake uninstall --force` to skip confirmation or `kakikake uninstall --force --json` for automation. These commands still preserve your data and request a normal shutdown of active background watchers.

---

[User guide](./docs/guide/README.md) · [Design](./docs/design/README.md) · [Development](./docs/development/README.md) · [Build from source](./docs/development/build.md)
