# Ubuntu と macOS で保存した一行を開く

保存と上書きの動作を確かめるため、新しい作業フォルダとデータフォルダを作ります。手元のメモを取り込む場合は、バックアップを残し、編集用のコピーを作って `vault init` に `--include-existing` を付けます。同期を試すときは、送信対象と保存先を先に確認してください。

| 実行ファイルの対象 | 展開先 |
| --- | --- |
| WSL Ubuntu 24.04 x86_64 | Linux 側のローカル領域。`/mnt/c` など Windows の共有ドライブは対象外です |
| macOS 27.2 arm64 | Apple Silicon のローカル領域。`/tmp` はリンクのため実体の `/private/tmp` を使います |

対応するアーカイブを新規の専用フォルダに展開し、`kakikake` とこの案内のある場所をターミナルで開きます。以下の例は bash または zsh、Python 3 と Git を使います。ビルド済みの実行ファイルに Rust は不要です。配布用の署名・公証はしていません。OS が起動を止めたら保護設定を変更せずに中止してください。

## 始める前に

- 作業メモは平文です。履歴データベースの履歴本文と Git へ送る内容は暗号化します。Windows の DPAPI に相当する機器固有のキー保護はありません。ローカルキーと同期キーは所有者だけが読めるファイルです。同じ利用者のプロセスから読める点に注意してください。
- Unix のファイルロックは協調式です。別のアプリがロックを無視する場合があります。保存を終えてから追記・同期し、同じメモを同時に書き換えないでください。自分で管理できる場所を使ってください。
- 以前のバージョンでは開けなくなる操作があります。履歴を整理した端末、隔離の解除・破棄を確定した端末、配布停止後のリネームを記録した端末に影響します。共有整理は次に接続するほかの端末も含めて全端末に対応バージョンが必要です。下の例ではこれらの操作を行いません。

## 一つの端末で保存・上書き・追記を確かめる

括弧を含めてブロック全体を実行します。最初に表示される試験場所を控えてください。自動記録を手動で始め、エディタでの保存に相当するファイルの書き換えを行います。その後、以前の一行を開き、新しいバージョンに続きを書き、停止します。

```sh
(
  set -eu
  umask 077
  kk="$PWD/kakikake"
  parent=$(cd -P -- "${TMPDIR:-/tmp}" && pwd -P)
  trial=$(mktemp -d "$parent/kk-local.XXXXXXXX")
  printf '試験場所  %s\n' "$trial"
  export KAKIKAKE_HOME="$trial/管理"
  notes="$trial/作業"
  local_notes() { "$kk" --vault "$notes" "$@"; }
  "$kk" vault init "$notes" --device "試験A"
  local_notes watch start
  trap 'local_notes watch stop >/dev/null 2>&1 || true' EXIT
  first=$(local_notes add --new "献立.md" "昨日の案はスープ" --json |
    python3 -I -B -c 'import json,sys; print(json.load(sys.stdin)["ref"])')
  printf '%s' "今日はパンを焼く" > "$notes/献立.md"
  local_notes scan
  local_notes search "スープ" --history
  local_notes show "$first"
  current=$(local_notes log --limit 1 --json |
    python3 -I -B -c 'import json,sys; print(json.load(sys.stdin)["items"][0]["ref"])')
  local_notes add --to "$current" "次はくるみを試す"
  local_notes status --path "献立.md"
  cat "$notes/献立.md"
  printf '\n'
  local_notes watch stop
  trap - EXIT
  local_notes watch status
)
```

`show` に昨日の一行が出ます。最後のファイルに残るのは「今日はパンを焼く」と「次はくるみを試す」の2行です。自動記録は自動起動に登録されません。通知のほか定期的にも照合します。保存前に消した入力や、次の保存ですぐ上書きした全ての中間状態は残せません。

開発ビルドでは、Vim などの置換保存もデフォルトで同じ文書の変更として記録します。差し替えるたびに確認したい場合は、事前に[置換保存を保留する設定](../../guide/sync.md#文書が入れ替わる場所だけ置換保存を保留する)を使います。`identity_unknown` が出たら、`status` で理由と確認手順を調べます。

## 同じ端末の二つの独立した領域で往復する

外部通信を使わず、別の試験場所に2組の作業フォルダ・データフォルダと新しいローカル bare Git を用意します。A から B へ送り、B の追記を A で開き直します。

```sh
(
  set -eu
  umask 077
  kk="$PWD/kakikake"
  parent=$(cd -P -- "${TMPDIR:-/tmp}" && pwd -P)
  trial=$(mktemp -d "$parent/kk-sync.XXXXXXXX")
  printf '試験場所  %s\n' "$trial"
  bare="$trial/同期.git"
  key="$trial/テスト用の同期キー.kr"
  export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_ALLOW_PROTOCOL=file
  git init --quiet --bare --template= --object-format=sha1 "$bare"
  ko_a() { KAKIKAKE_HOME="$trial/管理A" "$kk" "$@"; }
  ko_b() { KAKIKAKE_HOME="$trial/管理B" "$kk" "$@"; }
  ko_a vault init "$trial/A" --device "A" --git "$bare" --key-file "$key"
  ref=$(ko_a add --new "朝.md" "パンを焼いた" --json |
    python3 -I -B -c 'import json,sys; print(json.load(sys.stdin)["ref"])')
  ko_a sync
  ko_b vault join "$trial/B" --device "B" --git "$bare" --key-file "$key"
  ko_b show "$ref"
  ko_b add --to "$ref" "温かいうちに食べた"
  ko_b sync
  ko_a sync
  ko_b sync
  ko_a show "$ref"
  ko_a status --path "朝.md"
  cmp "$trial/A/朝.md" "$trial/B/朝.md"
  cat "$trial/A/朝.md"
  printf '\n'
)
```

`cmp` が何も表示せずに終わり、最後に同じ2行が出ます。ファイル名や本文は通常の作業フォルダに残り、Git の過去のコミットにも暗号文は残ります。配布停止は完全消去を意味しません。

## 確認を中断したとき

- 想定外の結果があれば、同じ操作を繰り返す前に試験場所と原本を保全してください。最初の例で自動記録の確認が必要なら、`KAKIKAKE_HOME="<控えた試験場所>/管理" ./kakikake --vault "<控えた試験場所>/作業" watch status` で調べ、実行中なら同じ指定で `watch stop` を使います。macOS では異常終了時に使い終わったソケットが残る場合があります。次回は別の名前を使います。
- ロックや読み取り失敗があれば、開いているアプリで保存を完了し、`scan` と `status --path` で再確認します。途中の保存にもう一度追記しないでください。リンクのある経路や複数のハードリンクがあるファイルは避けてください。
- 取り出し・復元・救出は平文です。Unix では強制終了後に、指定した単一ファイルや一括出力の途中の内容、所有者専用の一時ファイルが残ることがあります。`.Kakikake-出力未完了.txt` があれば未完了です。完了が不明のときも元の記録と同期キーを残し、新規の場所でやり直します。
- 試験場所は自動では消えません。例ではテスト用の同期キーも同じ端末に置いています。機器故障に備えたバックアップにはなりません。括弧の外では元の環境変数とファイル作成設定に戻ります。
