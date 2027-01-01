# Design

English · [日本語](./README-ja.md)

The [architecture diagrams](./design.md) follow a note as you record it on one device, open it on another and send an edit back. The design documents linked below are in Japanese and include proposals. Check the [user guide](../guide/README.md) for available commands.

## Goals and specifications

- The [concept](./concept.md) explains how a single recorded line can help you pick up a task again.
- The [user specification](./user-spec.md) and [CLI specification](./cli-spec.md) cover workflows, JSON formats, exit codes and acceptance criteria.
- [Recording and disclosure](./secret-access.md) describes access to original files and the conditions for displaying and sharing detected information.
- The [release and installation proposal](./release-lifecycle.md) covers publishing, installation, upgrades and removal.

## Implementation

| Topic | References |
| --- | --- |
| Component responsibilities | [Single-device architecture](./design.md#1台のpcの構成) · [Rust modules](./rust-design.md#モジュールと処理の分担) · [Tests for design examples](./rust-design.md#設計例のテスト) |
| Stored data | [History types](./data-model.md#履歴と読み取りのクラス図) · [SQLite layout](./data-model.md#ローカルの保存先) · [Remote data](./data-model.md#同期先のデータ構成) |
| Saving a file | [File discovery](./implementation.md#ファイルを見つける) · [Writes and recovery after restart](./implementation.md#書き込みの状態遷移) |
| Concurrent edits | [Current version and conflicts](./implementation.md#現在のバージョンを決める) · [Concurrent uploads to GitHub](./github-storage.md#2台が同じ時点から送信した場合) |
| Confirming delivery and deletion | [Upload states](./sync-protocol.md#送信の状態遷移) · [Encryption and trust](./sync-protocol.md#暗号化と信頼の範囲) · [Erasure and returning devices](./sync-protocol.md#完全削除と復帰したpc) |

[Documentation](../README.md) · [Development](../development/README.md)
