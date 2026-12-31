# 一括出力の確認時に原本と記録のずれを検知する

- 状態 完了
- 担当 Kakikake｜Rust実装（内ループ）
- 依頼元 内ループ責任者
- 関連 [外007](../outer/007-recovery-export.md) ／ [内004の独立QA](004-recovery-qa.md)

## 目的と範囲

P1a の独立QAから、vault export と backup create はプレビュー後の未走査の保存があっても旧版を出して complete=true とするとの報告。現作業ツリー（削除前の履歴を --history 付きバックアップに含める修正済み）を基準に、未記録・読み取り不能・外部変更を見落として完全と表示しないよう直す。確定時に原本の状態を再確認し、プレビュー後の対象の変化では確認IDを失効して出力先も控えも作らない。すでにずれた状態を再プレビューした際は不足と次の行動を伝える。部分出力なら既存の終了8・omissions に合わせ、再走査で記録が追いついた通常時に復帰できること。原本と記録に変更を加えず、記録されていない本文・非表示や隔離済みのパス・本文・指紋を出力に出さない。未登録のファイル追加や改名、消失、同数で内容だけが異なる変化も考慮する。登録のないバックアップ検証・復元は作業原本不要のまま。

編集範囲は src/live/recovery.rs、src/live/recovery/plan.rs、必要なら新規 src/live/recovery/working.rs、tests/live/recovery.rs とその配下のみ。その他の変更が必要なら先に責任者へ。隔離編集は責任者が別に扱う。進行中の共有ツリーを戻さず対象限定で整形、必要なら target/inner-git か target/inner-working 以下でビルドを分離。架空メモ・新しい隔離領域・ローカル bare Git のみ。設定変更、外部通信、他セッション、コミット・プッシュなし。

## 完了条件

両コマンドについて旧版の実測と変更後の回帰、正常・保留・再開・秘匿・未作成を確認し、変更範囲・試験結果・残る制約を本票に記して返却。利用者への約束や編集範囲が変わるときは責任者へ戻す。

## 経過と結果

- 2026-12-31 01:02 UTC　内ループ責任者　外007の追加対応を依頼。
- 2026-12-31 01:02 UTC　Rust実装担当　受領。現作業ツリーの分離版で両コマンドを再現してから、原本の再照合と確認IDの失効を検証する。
- 2026-12-31 01:13 UTC　Rust実装担当　実装と対象回帰を完了。内ループ責任者へ返却し、統合版の独立QAと受け入れ判定を依頼する。

### 再現と修正

- 受領時の共有ツリーを `target/inner-working/input` に分離。初回のコピーで不足した `src/live/help.txt` を加えた111ファイルが基準。通常削除前の保持版を履歴バックアップに含める修正も入っている。
- 旧版で `vault export` と `backup create` のプレビュー後に同じ長さの別内容を保存。未走査のまま確定すると、双方とも終了0・`complete=true`。平文と、暗号化バックアップを新規先へ復元した原文はいずれも旧版だった。両コマンドの先行試験を含む追加5件の失敗を確認した。
- [原本の照合](../../src/live/recovery/working.rs)を[一括出力](../../src/live/recovery.rs)のプレビューと確定に共通で追加。作業フォルダの実体を固定し、走査対象の相対名、実体ID、内容全体と読み取り可否を確認IDの検証に使う。照合の前後でも対象一覧が変われば確定しない。出力する本文は従来どおり記録済みで許可された版だけ。照合用の値は出力計画・履歴索引・バックアップに保存しない。自動の走査や原本・履歴への書き込みは行わず、既存の確認票発行に必要な管理カウンターの更新は維持した。
- 古い確認IDでは終了5 `confirmation_required`。出力先・控えとも未作成。再プレビューは終了0の `complete=false` で、未記録の変更・追加は `unrecorded`、見当たらない原本は `working_copy_missing`、読み取り・列挙不能は `working_copy_unreadable` を `omissions` に示す。列挙不完全時は消失扱いにしない。通常表示と JSON の `next_step` で元のPCで保存を終え、`scan`・`status`・`--preview` を行うよう案内。部分出力を確認して確定すると終了8。記録が追いつけば新しい確認IDで完全な出力に復帰する。

### 確認範囲

- [追加の実プロセス試験](../../tests/live/recovery/working.rs)6件。両コマンドで同じ長さ・更新時刻での保存、同数の不足のまま再編集、追加・改名・消失・同じ内容での実体置換、ロックと解除を検査。確定失敗時は未作成で原本と履歴を保持。非表示・未記録の本文とその指紋、非表示・未登録のパスが結果や履歴索引に混入せず、配布停止後の隔離編集も対象外。別の未登録環境での検証・復元にも作業原本は不要。
- 分離版のビルド、変更4ファイルに限定した整形検査、全ターゲット・全機能の Clippy（警告もエラー）が成功。Windows 実プロセスの復元・出力12件、隔離2件、ローカル9件が成功。別途、両コマンドで旧版と同じ入力を与え、通常表示と JSON の案内を照合した。
- 並行作業の取り込み確認用に `target/inner-working/cross/input` を別途固定。保存先検査などの変更を含む114ファイルでビルドし、復元・出力12件と保存先境界2件が成功。両分離版と共有ツリーで今回の4ファイルの SHA-256 が一致。Git に関わる試験は承認済みの通常ユーザー権限で、専用の一時領域とローカル bare だけを使った。
- 照合は各ファイルを安定して読めた時点で行う。フォルダ全体の同時スナップショットは取得しない。照合後の再保存、観測の間に同じ実体・内容に戻った変更、読み取り不能のままの内部の変化は検出保証外。未確認の原本があれば完全とは表示しない。外部サービス、実データ、書き込み中断、全試験群と独立判定は今回の確認外。

### 再現と提出版

分離版での対象試験。試験プロセスの一時先は各分離領域の `tmp` を使った。

```powershell
rtk proxy "$HOME\.cargo\bin\cargo.exe" test --locked --offline --manifest-path target/inner-working/input/Cargo.toml --target-dir target/inner-working/isolated --test live -- recovery:: quarantine:: local:: --test-threads=3
rtk proxy "$HOME\.cargo\bin\cargo.exe" test --locked --offline --manifest-path target/inner-working/cross/input/Cargo.toml --target-dir target/inner-working/cross/isolated --test live -- recovery:: output_boundaries:: --test-threads=3
```

`target/inner-working` の入力一覧と提出ファイルの SHA-256。分離版では下記の Rust 4ファイルのみ変更し、`plan.rs` やバックアップ形式には変更なし。

```text
7676f0379b74e72d8aa21bbceace7d6d48c649ae6f190ba14b44faaca6f96101  before.sha256
01b0bd4361920cf96402d65519888b300313757117afe0f7c02c5234135dd1cf  after.sha256
49bccf4373fe838fffa163287ce7ddaed18054903a093b0b779590c95c15740b  cross/before.sha256
3a00ad3cc44b560e0a502b224cbebb7b00d5f7da208f60d968d2d7f60808e858  src/live/recovery.rs
2f83b68522b3e7b52a9c9bc4a9b0884fdd6a9b41a43bac47c2a22cf248864e82  src/live/recovery/working.rs
97688e8644f8f113a9bbb1286b3fa6dae9e91b0e9451e3540d45f944d3144353  tests/live/recovery.rs
38ed58dfcb647371fe5a06ec057760148722fc2296728ad9745ba5040291571e  tests/live/recovery/working.rs
```
