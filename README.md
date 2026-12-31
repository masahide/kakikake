# Kakikake（書きかけ）

普段のエディタで保存したメモの履歴を残し、上書き前の文章を探せるコマンドラインツールです。Windows、Mac、Linux の間で暗号化して同期できます。

## インストール

**Windows x64** · PowerShell

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.3/install.ps1 | iex
```

**Apple Silicon Mac・Linux x86_64** · ターミナル

```sh
curl -qfsS https://raw.githubusercontent.com/masahide/kakikake/main/install.sh | sh
```

Mac・Linux ではターミナルを開き直すか、`. "$HOME/.kakikake-preview/env"` を実行します。

## 初めての方へ

使い方に合わせて、最初の登録方法を選びます。

- [この端末だけで記録する](./docs/guide/first-use.md)
- [GitHub で複数の端末を同期する](./docs/guide/sync.md)

[履歴の検索と表示](./docs/guide/README.md#以前の文章を探す) ／ [バックアップと復元](./docs/guide/restore.md) ／ [対応環境と注意事項](./docs/guide/notes.md)

## アンインストール

自動記録を使っている場合は `kakikake watch stop` で停止します。メモ、履歴、キーファイルは残ります。

**Windows**

```powershell
irm -UseBasicParsing https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.3/uninstall.ps1 | iex
```

**Mac・Linux**

```sh
curl -qfsS https://raw.githubusercontent.com/masahide/kakikake/main/uninstall.sh | sh
```

---

[ユーザーガイド](./docs/guide/README.md) ／ [設計](./docs/design/README.md) ／ [開発記録](./docs/development/README.md) ／ [ソースからビルドする](./docs/development/build.md)

既存の同期先で開発版を使う場合は、手動・自動での同期を始める前に[全端末の移行手順](./docs/guide/sync.md#パック対応版への移行)を確認してください。
