# Kakikake

English · [日本語](./README-ja.md)

Kakikake records the notes you save in your usual editor. Search for a line you overwrote, open an earlier version, or sync encrypted history across Windows, Mac and Linux.

<a id="インストール"></a>

## Install

The commands below install the latest stable release. If a stable release isn't available yet, choose a prerelease from the [release list](https://github.com/masahide/kakikake/releases). To try an unreleased feature, [build from source](./docs/development/build.md).

**Windows x64** · PowerShell

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/latest/download/install.ps1 | iex
```

**Apple Silicon Mac and Linux x86_64** · bash or zsh

```sh
curl -fsSL https://github.com/masahide/kakikake/releases/latest/download/install.sh | sh
```

On Mac and Linux, open a new terminal or run `. "$HOME/.kakikake-preview/env"`.

## Upgrade

If you installed v0.2.0 or v0.3.1 in the default location, stop the watcher for each folder and rerun the install command above. Mac and Linux require `lsof` to check for open files. The installer verifies the old package and receipt, switches the command on PATH and keeps the earlier version directory. Run `kakikake watch start` in each folder where you want automatic recording again.

## Choose a language

In [development builds](./docs/development/build.md), run `kakikake --lang en --help` for English or `kakikake --lang ja --help` for Japanese. Set [`KAKIKAKE_LANG`](./docs/guide/README.md#choose-a-language) to keep using your preferred language.

<a id="初めての方へ"></a>

## Get started

Run the setup wizard in a terminal. Use the arrow keys and Enter to choose a working folder and sync options.

```sh
kakikake setup
```

See [Setup and automation](./docs/guide/setup.md) for GitHub, 1Password, resuming setup and commands for AI agents.

- [Record changes on this device](./docs/guide/first-use.md)
- [Sync across devices with GitHub](./docs/guide/sync.md)

[Search and read history](./docs/guide/README.md#find-an-earlier-version) · [Back up and restore](./docs/guide/restore.md) · [System requirements and limitations](./docs/guide/notes.md)

<a id="アンインストール"></a>

## Uninstall

Stop automatic recording with `kakikake watch stop`. The uninstaller leaves your notes, history and key files in place. In the default location it removes the active version. To remove only a retained release (v0.2.0 or v0.3.1), set the environment variable `KAKIKAKE_UNINSTALL_VERSION` to that exact tag in a fresh terminal before running the command below. This preserves PATH for a different active version. Clear the variable afterwards. For prereleases and custom installations, use the uninstaller from the [matching release](https://github.com/masahide/kakikake/releases).

**Windows**

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/latest/download/uninstall.ps1 | iex
```

**Mac and Linux**

```sh
curl -fsSL https://github.com/masahide/kakikake/releases/latest/download/uninstall.sh | sh
```

---

[User guide](./docs/guide/README.md) · [Design](./docs/design/README.md) · [Development](./docs/development/README.md) · [Build from source](./docs/development/build.md)
