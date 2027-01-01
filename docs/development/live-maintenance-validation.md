# M3 の検証記録

**Windows で書いた原文に Mac で追記し、さらに WSL Ubuntu で書き足した全文を Mac で読めた。** Windows と Mac の物理PCは2台。WSL は Windows 上の追加の利用環境である。試験では各端末に作業場所を用意し、テストファイルと試験専用の同期先を使った。実際の仕事で再開が早くなるか、日常のデータに適用するかは[未確認](./current-iteration.md)。

[Windows の例](./trials/windows-maintenance.md) ／ [Ubuntu・macOS の例](./trials/unix.md) ／ [Windows 初期ビルドの結果](./live-validation.md) ／ [独立QAの原報告](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/017-m3-qa.md)

**Windows M3 の自動記録中には保存の競合があった。** 独立QAの端末別試験は Windows 168/168、Ubuntu 20/20、Mac 22/22。Windows で[保存の再試行が必要だった条件](#windowsで保存が重なるとき)も含む。Windows では保存を妨げた M3 の自動記録を避ける。[Windows M4 の再試験](./live-windows-watch-validation.md)は別の実行ファイルで行った。

## 提出物と利用条件

| バージョンと対象 | 実行前に確認すること |
| --- | --- |
| `kakikake-m3-windows-x64.zip` | Windows x64、ローカル NTFS、PowerShell 7。Git 同期には Git for Windows が必要。例ではコマンドの出力を UTF-8 として読み取る |
| `kakikake-m3-ubuntu-x86_64.tar.gz` | WSL Ubuntu 24.04 x86_64、Linux 側のローカル領域。Windows と共有するマウントは対象外 |
| `kakikake-m3-macos-arm64.tar.gz` | macOS 27.2、Apple Silicon。実体パスを指定する。実行ファイルの整合性を確認したが、配布用の署名・公証は行っていない |

検証用の作業領域と履歴データベースを環境ごとに用意した。Unix の例では bash または zsh、Python 3 と Git を使った。

- **平文の範囲がある。** 作業ファイル、取り出し、復元、隔離した編集の救出は平文。Windows のローカルキーは DPAPI を使う。Unix のローカルキーとキーファイルは所有者専用のファイルで、同じ利用者のプロセスから読める。Unix のロックには他のアプリの協力が要る。同じファイルを同時に編集しない。
- **送信成功と受信完了を区別する。** 相手が停止中なら受信を確認できない。配布停止後も原本、未接続端末、Git の過去のコミットやキャッシュ、GCS の旧世代に記録が残り得る。`erased=false` と `erasure.reasons` を確認する。[完全削除の制約](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/012-erasure.md)を参照。
- **対象は安定して読み取れた保存結果に限る。** 未保存の入力や短時間に上書きされた全ての途中状態は保証しない。照合はファイル単位で、照合後の保存は次の照合が必要。`scan` と `status --path` で未記録分や読み取り失敗を確認できる。

## Windowsで保存が重なるとき

**エディタに保存エラーが出たら、変更を開いたままにする。** その試験の `watch stop` を実行し、別名で安全な場所に内容を残す。原本の保存後に `scan` と `status --path` を使う。エディタが保存を諦めた内容を Kakikake が代わりに書き出すことはできない。

| 先にファイルを開いた側 | 起きること |
| --- | --- |
| エディタが書き込み中 | Kakikake が読み取れず、検索が一部結果で終了8になる場合がある。無関係なファイルは読める。解放後に自動記録が再照合する |
| M3 が原本を照合中 | M3 の読み取りは同時の書き込みと置換を共有しない。エディタ側が開き直すと Windows が共有違反で拒否する場合がある。編集側で再保存が必要 |

[保存比較](../../devtools/src/windows/contention.rs)は4,096バイトの原本を約5ミリ秒間隔で開き直した。書き込み前の共有・ロック違反だけ、直前の保存を確認してから編集側が2ミリ秒待って再試行した。ファイルを開くと同時に切り詰める動作は使っていない。

| 自動記録と全体照合 | 再試行が必要だった保存数 | 観測した履歴数 |
| --- | --- | --- |
| 停止し、最後に手動走査 | 1,000回ずつ3回で0、0、0 | 各2件 |
| デフォルトの自動記録 | 1,000回ずつ3回で4、5、5 | 各7件 |
| 100ミリ秒の全体照合 | 1,000回で38 | 47件 |

デフォルト条件での編集側の再試行はファイルを開くまで最長7.15ミリ秒。拒否された全回で直前の内容を保持し、再保存後は最初と最後のバージョンを含む各記録の全文が一致した。100回分を開いたまま保存する別条件では、解放後に手動走査なしで復帰した。[独立QA](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/017-m3-qa.md)でも別の1,000回で共有違反32が4回あり、編集側が再試行した。編集アプリが自動再試行するか、負荷の異なる環境でどれほど待つかは未確認。

## 自動記録の停止と再開

[同じOS内のローカル Git 試験](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/013-endurance.md)では、片側が停止中に、稼働側で最初のバージョンを上書きし、停止側で新しいメモを2回保存した。その間、相手への未着と停止側で変更前の内容を確認した。再開して双方で追記を照合し、4件のバージョンIDと最初のバージョンの原文が一致した。両側ともバックグラウンドプロセスの再起動で履歴件数の増減はなかった。

| 確認したバージョン | 片側の停止 | 起動後から再開、追記、双方停止まで |
| --- | --- | --- |
| Windows rc3p2 | 7,200.2秒 | 7,385.4秒 |
| Windows M3 | 7,200.1秒 | 7,385.3秒 |
| WSL Ubuntu M3 | 300.0秒 | 482.9秒 |
| macOS M3 | 300.1秒 | 483.1秒 |

OS 自体の再起動や自動起動の登録は行っていない。

## 2台の実機と3環境の往復

[外006](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/006-two-pcs.md)・[外022](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/022-wsl-github.md)は同じ M3 で確認した。独立QAのローカル試験と実通信の結果を分ける。実時間3日間の仕事の代わりに、[3日間の引き継ぎ](../design/user-spec.md#仕事を引き継ぐ3日間)で想定した操作を短時間で行った。

| 操作 | 観測 |
| --- | --- |
| Windows で同期を停止し、以前のメモの上書き、画像、調査メモと日誌の履歴5件を保存。レビュー25回、別件1,000回を追加 | 調査メモは最新20件の外。停止中は送信待ち。再開して1,030件を保存 |
| Mac で参加し、以前の調査に戻る | バージョンIDで元の調査メモを開け、以前のバージョンだけの一文を履歴検索で特定。日誌の原文と添付画像の全バイトも一致 |
| Mac の同期を止めて追記し、送信を再開 | 停止中は Windows に未着。送信後も Windows 受信前は未確認。受信後は両方向の確認が取れ、1,031件のバージョンIDと追記前後の原文が一致 |
| WSL も参加し、同期を止めて続きの一文を追記 | 既存の対話シェルで利用できる SSH エージェントを使用。製品で受信と送信を確認。通常の非対話起動では同じエージェントを使えなかった |
| WSL から1件を送信し、Windows だけ同期 | Windows は受信済みで1,032件。同期していない Mac は未確認のまま1,031件。Mac のファイルは自身の追記まで |
| Mac を再同期した後、WSL と Windows も確認 | Mac は受信1件、反映1件、送信0、競合0。WSL から両方とも受信済み。3環境で全1,032件のバージョンIDの集合と作業ファイルの全バイトが一致。原文、Mac追記後、WSL追記後の3件を各環境で確認。再送なし |

Mac の停止中は同期コマンドを実行せず自動記録も動かしていない。物理回線の切断や電源断は行っていない。Mac のホスト鍵は本人の別経路での照合と登録許可を受けた1件を登録。エージェントの転送は指定 Mac からの GitHub 通信に必要な接続だけで、都度終了した。SSH の秘密鍵はコピーしていない。

既存の非公開試験先に[専用ブランチと独立キャッシュ](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/015-isolated-git.md)を新設し、以前の参照1件が不変であることを照合。最終状態を新しいローカル Git に取り直し、9コミット・258ツリー・重複を除く1,041個の blob を確認した。全 blob は `KKG1` 形式。指定したテスト本文、ファイル名、画像、キーファイルや接続先の元のバイト列は見つからなかった。ファイルの保存形式と既知の入力についての確認で、暗号方式の強度評価は含まない。

## 問題を確認したバージョン

| 項目 | 経過と根拠 |
| --- | --- |
| 長い管理パス | [P1b の独立QA](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/007-path-qa.md)は22組合格。Windows の通常表記のキャッシュ予定パス長を UTF-16 単位で測定。205・239・251で参加と往復。252・260・340で登録前に停止し、原本、キーファイル、未送信分を保全。短いデータフォルダで再開。作業フォルダの長さ一般を保証しない |
| 復元・隔離 | [P1a](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/004-recovery-qa.md)は38件中31件合格・6件差し戻し・1件保留。[P1b](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/006-recovery-recheck.md)は同じ38件と追加24件を含め62件合格。データフォルダへの出力を拒否し、原本変更後の確認IDを失効。後から保存した隔離編集も救出可能。`backup create --history` は通常削除前の保持中のバージョンを含む。平文への取り出しでは `--deleted` の明示が必要 |
| 中断時の出力 | [内008](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/008-output-interruption.md)の指定先外の平文と作成途中の復元キー、[内009](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/009-output-recheck.md)の印のない空フォルダに対処。正式な出力名を作る前に未完了表示を用意。Windows の[内012](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/012-output-marker.md)で100条件と補足50条件を確認。M3 と同一の製品入力104件を使う専用複製でも、原本・履歴データベース96条件と出力100条件が通過 |
| 共有整理 | [P2a](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/011-retention-qa.md)では参加端末が増えた後に古い一覧を表示し、再確認しても先に進めなかった。誤った整理は観測なし。同期先の変更を検知したら `shared_catalog_changed` と `sync` の案内を返す。容量は以前のバージョンの原文量での見積り。実際に空くバイト数やクラウド使用量は不明 |
| Windows の再判定 | [M2](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/014-windows-m2-qa.md)で整理34回と実停止18回を含む出力等95回が通過。コードページ932で同梱例のJSON読み取りに失敗。M3では子プロセスの標準出力だけUTF-8で読み、責任者の手順試験で932・65001の各6ブロックが完走。独立QAでも同梱手順4回、整理・案内36回、出力等95回、既存機能24回、保存・別名9回が通過 |
| Unix 自動記録と原本 | [内013](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/013-unix-watch.md)の自動記録と通信を統合。Linux で読み取り自身が通知を繰り返すのを抑制。[U4](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/inner/016-unix-qa.md)の独立試験は Ubuntu 18件、Mac 20件合格。M3でも責任者が各OSのアーカイブを展開して案内2ブロックを完走 |
| 容量不足・応答喪失 | [SQLite の模擬障害](../../src/live/ledger/tests.rs)、[GCS の通常試験](../../devtools/src/gcs/mod.rs)と[復旧試験](../../devtools/src/gcs/mod.rs)を実施。Windows M3 でローカルエミュレーターの容量不足と同期・整理・配布停止の反映直後の応答喪失から再照合。再送の重複なし。旧オブジェクトの残存を確認 |
| 保守 | [書き込み途中の判定](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/014-refactor.md)を8ファイル10か所から1つに集約。変更の前後とも314件通過。空き容量の値を除き、整理23組・隔離18組でJSONが一致 |

**中断後に確認すること**　`.Kakikake-出力未完了.txt` が残るフォルダは未完了。Windows でも空の一時フォルダ、案内、暗号化した途中の出力、先に作成した復元キーが残り得る。Unix では指定先の一部や所有者専用の一時ファイルも残り得る。バックアップは本体と復元キーを組にして検証し、別の場所へ復元して照合する。成否が不明なら原本と復元キーを保持し、[再開手順](./trials/windows-maintenance.md#不足と中断の見分け方)に従う。

## 残る確認

- [Windows のリンク](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/005-link-qa.md)はファイル・ディレクトリとも作成時にエラー1314。権限や設定を変更せず両方を作れる Windows 環境で独立確認が必要。Unix のリンク試験とは別に保留する。
- [電源断、物理障害、実際のディスク満杯](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/008-interruption.md)は専用機材と復元条件が必要。試験プロセスの強制終了や SQLite の模擬障害からは判定できない。
- [実際の GCS](https://github.com/masahide/kakikake/blob/2f82823071936403f2dc525b18e0afb5942236a5/tasks/outer/010-gcs.md)には試験先、権限、費用の範囲と終了条件が必要。実時間の保持期間経過、完全消去、実機の再起動、日常利用や本人への効果も未確認。

## 提出物の照合

3環境に使った入力は [M3 のソース](https://github.com/masahide/kakikake/tree/b76685f0ee7858c3bde6c70cb29923bd22f0cfdf) から取り出せる。後続の Windows M4 とはコードと試験が異なる。固定アーカイブや試験データは本体リポジトリに含めていない。

Windows、Ubuntu、macOS で Rust 1.101.0 を使用。Unix では公式資材の SHA-256 を照合し、専用一時領域にだけ展開してオフラインビルドした。M3 のソース、試験など119ファイルの一覧 `files.sha256` の SHA-256 は `834ad329e047c7c793569e41481fa62d83f8d209582d10fc3651036c78738a09`。

| 対象 | アーカイブの SHA-256 | 展開した実行ファイルの SHA-256 |
| --- | --- | --- |
| Windows | `99049f622da10e93cf1dbce2b57c9e810439a7d3c28e5bb717f5a687ce680cba` | `8445cf80e7365c68f8d5d207d3790279906b78dff40149be1cb2e2fabbf74fc5` |
| Ubuntu | `9380f735fddec7f82a1d959aec7234dff71dc64436b0ac5ddd2df4469c1afb28` | `234d7da3da26cb913d423b74b67bc59ade3d21142496ba6d52935e920f2667e4` |
| macOS | `df1925db385e688dfd452e14b189861255e8ccecf17907e453c34c1df91a32cd` | `7831090f051d2ce5c110d1949fe3af61ec8d7e40555a7f4dd6c7ada6236198bc` |

同梱案内は Windows が `b3555d161608a3cb443d3e2336aba9284ac95956ae302a9dcf0db7c4e6f24d98`、両 Unix が `691b03f4a98f7a70a6c4755293f29d255993bfe81e1b024c9bba0b0e032d770c`。アーカイブは Windows では `Get-FileHash -Algorithm SHA256`、Ubuntu では `sha256sum`、macOS では `shasum -a 256` にファイル名を渡して照合できる。

ビルド時の回帰は Windows 323件、Ubuntu と macOS 各301件。Windows の連続保存は初回に一時的な読み取り失敗が残り、検索が終了8になった。同じ入力を再実行すると通過した。後から [自動記録の試験](../../tests/live/watch.rs) だけを更新。最後に保存した内容を読めるまで待ち、読み取り失敗を意図的に起こす別条件では未記録の表示と手動操作なしの復帰も検証した。製品入力104件は同一。追加後は Windows 324件、Ubuntu と macOS 各302件が通過し、整形・Clippy も通過した。

[配布ファイルの作成](./build-ja.md#github-actions-で配布ファイルを作る) ／ [Windows の手順再現](../../devtools/src/windows/manual.rs) ／ [自動記録の時間計測](../../devtools/src/endurance.rs) ／ [履歴データベース・原本の中断](../../devtools/src/windows/recovery/ledger/mod.rs) ／ [出力中断](../../devtools/src/windows/recovery/output.rs)
