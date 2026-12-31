# Kakikake（書きかけ）

普段のエディタで保存したメモの履歴を残し、上書き前の文章を探せるコマンドラインツールです。Windows、Mac、Linux の間で暗号化して同期できます。

## インストール

以下のコマンドで最新の正式版をインストールします。正式版の公開前は、[リリース一覧](https://github.com/masahide/kakikake/releases)からプレリリースを選んでください。

**Windows x64** · PowerShell

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/latest/download/install.ps1 | iex
```

**Apple Silicon Mac・Linux x86_64** · bash / zsh

```sh
(set -o pipefail && curl -qfsSL --proto '=https' https://github.com/masahide/kakikake/releases/latest/download/install.sh | sh)
```

Mac・Linux ではターミナルを開き直すか、`. "$HOME/.kakikake-preview/env"` を実行します。

## 初めての方へ

使い方に合わせて、最初の登録方法を選びます。

- [この端末だけで記録する](./docs/guide/first-use.md)
- [GitHub で複数の端末を同期する](./docs/guide/sync.md)

[履歴の検索と表示](./docs/guide/README.md#以前の文章を探す) ／ [バックアップと復元](./docs/guide/restore.md) ／ [対応環境と注意事項](./docs/guide/notes.md)

## アンインストール

自動記録を使っている場合は `kakikake watch stop` で停止します。メモ、履歴、キーファイルは残ります。

以下は最新の正式版用です。旧版やプレリリースを削除する場合は、[インストールした版のリリース](https://github.com/masahide/kakikake/releases)にある `uninstall.ps1` または `uninstall.sh` を使ってください。

**Windows**

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/latest/download/uninstall.ps1 | iex
```

**Mac・Linux** · bash / zsh

```sh
(set -o pipefail && curl -qfsSL --proto '=https' https://github.com/masahide/kakikake/releases/latest/download/uninstall.sh | sh)
```

---

[ユーザーガイド](./docs/guide/README.md) ／ [設計](./docs/design/README.md) ／ [開発記録](./docs/development/README.md) ／ [ソースからビルドする](./docs/development/build.md)
