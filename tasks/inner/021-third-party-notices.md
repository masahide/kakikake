# 試用版の依存資材と同梱すべき表示を整理する

- 状態 完了
- 担当 Kakikake｜配布資材の点検
- 依頼元 内ループ責任者
- 関連 [外026](../outer/026-public-release.md) ／ [M3](../../docs/development/live-maintenance-validation.md) ／ [M4](../../docs/development/live-windows-watch-validation.md)

## 目的と範囲

GitHub Releases のバイナリ3種を出す前に、同じ固定アーカイブのまま、同一リリースで配布する依存資材の著作権等の表示を用意する。対象は Windows M4 x64、WSL Ubuntu M3 x86_64、macOS M3 arm64。実際にビルドしたバージョン、固定 Cargo.lock、Rust 1.101.0、標準ライブラリ、ビルド時に含まれるネイティブ資材を区別し、必要な情報の欠落があれば報告する。リポジトリ自体のライセンス付与や法的判断は行わない。

- 編集対象はこの票と新規 `probes/third_party_notices.py` 等の専用生成コード、`target/inner-notices/` 内の作業用資材・提出物だけ。製品、固定アーカイブと本人のホームの資材を変更しない。提供可能な場合は `target/inner-notices/THIRD-PARTY-NOTICES.txt` の形で、既存の権利表示を省かず、元の資材から機械的に抽出・検証できるようにする。第三者の表示本文をチャットや作業票に転載しない。
- まずローカルの開発資材を読み取る。必要な場合は正規の配布元（Rust公式・crates.ioのCargo.lock固定版）だけから、この専用領域内に一時取得して照合する。ログイン・追加費用・端末設定変更・永続インストールなし。版や権利の根拠が不明な部分は明示し、独自の利用許諾を推定して作らない。
- Unixの実機には接続しない。本人のメモ・設定・認証情報・試験先は扱わない。送信、公開、コミットやプッシュ、他セッション起動は行わない。

## 完了条件

今回の3つのビルドに対する収録範囲、根拠・再実行方法、提出物の識別情報、未解決の条件と注意点を責任者に返す。公開実行と試用範囲を変える判断は含まない。

## 経過と結果

- 2026-12-31 03:39 UTC　内ループ責任者　配布前の資材点検を依頼。
- 2026-12-31 03:40 UTC　配布資材の点検　受領。Windows M4、Ubuntu・macOS M3 の固定入力、ローカルの開発資材から点検する。
- 2026-12-31 03:52 UTC　配布資材の点検　下記の照合と提出を完了。内ループ責任者へ返却。公開判断、製品ライセンス、配布条件の法的判断は含まない。

### 提出物

`target/inner-notices/THIRD-PARTY-NOTICES.txt`（UTF-8、3,430,285バイト）。SHA-256 は `e340d09a864c433bd5b5765e33a951b761543cbb05d87934eab601bdbc8b8f89`。同じリリースに添える候補はこの1ファイルのみ。作業用のキャッシュ、PDB、ビルド領域は配布に含めない。製品と固定アーカイブは変更していない。

| 固定版 | ターゲット | 通常依存 | ビルド時のみ・手続きマクロ |
| --- | --- | ---: | ---: |
| Windows M4 | `x86_64-pc-windows-msvc` | 92 | 16 |
| WSL Ubuntu M3 | `x86_64-unknown-linux-gnu` | 88 | 16 |
| macOS M3 | `aarch64-apple-darwin` | 87 | 16 |

- [M3](../../docs/development/live-maintenance-validation.md)と[M4](../../docs/development/live-windows-watch-validation.md)の入力一覧・各アーカイブ・各実行物を記録済みの SHA-256 と照合。`target/inner-review-m3`・`target/inner-review-m4` の対象は `target/kakikake-m3`・`target/kakikake-m4` の同名ファイルと一致。共通の Cargo.lock は `74b772a8ebfbac9bada7af74f966db703c4a62ebc6c1c9663c87c3a951234783`。
- 固定版ごとの Cargo.toml と Cargo.lock を使い、Windows上の `cargo tree --frozen --target` で `--edges normal,build` と `--edges normal,no-proc-macro` を比較。3対象の和集合は通常100件、ビルド時のみ16件。ロックされた対象外の28件は除外。最終リンク時の採用関数やUnixホスト上のビルド依存を直接記録した結果ではない。
- 全116件の配布ファイルがロックの SHA-256 と一致。うちローカル未収載の inotify 0.11.5、inotify-sys 0.1.8、mio 1.2.6、objc2-core-foundation と objc2-core-services 各0.3.2 は公式 `static.crates.io` から専用領域に取得した。単独の表示ファイル231件、ソースや同梱資料中の表示2,200箇所を抽出。ネイティブ資材は libsqlite3-sys 0.41.0 の SQLite 3.55.0、aws-lc-sys 0.48.0 の AWS-LC 5.16.0 とその内包資材を含む。webpki-roots 1.0.12、Windowsの jiff-tzdb 0.1.10（2026f）も収録。
- 全実行物の Rust 識別子は `4fe83d837d4fb63f0c49e9bf5c74ea07cb8ced25` で手元の Rust 1.101.0 と一致。公式 `COPYRIGHT-library.html` の全文、同版のライセンス文書、rust-src にある compiler-builtins、libm、libunwind、addr2line、object 等の表示を含む91件を収録。公式資料には他の対象の情報も含む。
- 再生成結果がバイト単位で一致。別処理で本文500件の長さと SHA-256、索引2,524参照、原本のファイル・範囲、公式 HTML の整形済み本文446件とリンク先を照合した。利用者名・作業端末のパスは検出されなかった。

### 再実行

[生成コード](../../probes/third_party_notices.py)をリポジトリ直下から実行する。Python 3.11以降、同じWindows版 Rust・Cargo 1.101.0 と rust-src、当時の crates.io 索引と配布ファイルのキャッシュ、`target/inner-review-m3`・`target/inner-review-m4` の固定入力とアーカイブを使う。通常はオフライン。上記Unix向け5件を補う初回だけ生成時に `--fetch-unix` を指定できる。

```powershell
python -I -B probes/third_party_notices.py
python -I -B probes/third_party_notices.py --check
```

### 責任者へ返す条件

- [Windows M4の作成手順](https://github.com/masahide/kakikake/blob/e4b8cad184cb88455346f853b152dfc8427a2a3e/probes/windows_trial.py)には `+crt-static` の指定がある。実行物の GUID・age と一致する手元の PDB で、MSVC 14.44.35207 の `libcmt.lib`・`libvcruntime.lib`、Windows SDK 10.0.26100.0 の `libucrt.lib` を確認。手元の Build Tools の再頒布案内は参照先のみで、適用される権利・条件を確認できていない。Microsoft の契約文書は添付していない。Unix の OS・SDK 由来の起動用オブジェクト等も最終リンク一覧がなく、独自の配布条件までは判定していない。
- macOS用 objc2 の2資材は配布ファイル内に独立した権利表示本文がない。元の宣言とREADMEの表示を保持し、宣言された選択肢の一つである Apache-2.0 の共通本文を Rust 配布物から参照。独自の著作権者名や利用条件は補っていない。
- 各アーカイブ内は実行物と案内のみ。同じリリースに別添する表示を、単独取得・導入時にも一緒に届ける方法と、上記未確認条件の扱いは内ループ責任者が公開前に判断する。Unix実機への接続、公開・送信、コミット・プッシュは実施していない。
