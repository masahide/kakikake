# 上書き前の一行を取り出す回帰試験

新しい一時フォルダの中に作業ファイルと専用のデータフォルダを作ります。最初のメモを書いてから登録するので `--include-existing` を付けます。次に同じファイルを上書きして `scan` で変更を記録します。自動記録や外部への同期は行いません。

どちらの例も、最後に `2  集合は北口` と表示されれば成功です。現在のファイルの2行目は「集合は南口」のままです。作業ファイルは平文で残ります。試験場所は画面に表示されます。自動同期されないローカルの一時領域を使ってください。

## Windows

新しい PowerShell 7 で、ブロック全体を実行します。`$kk` に開発ビルドの実行ファイルの絶対パスを指定しても試せます。

```powershell
$kk = (Get-Command kakikake -CommandType Application -ErrorAction Stop).Source
$trial = Join-Path ([IO.Path]::GetTempPath()) ("kk-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $trial -ErrorAction Stop | Out-Null
$trial
$notes = Join-Path $trial "notes"
New-Item -ItemType Directory -Path $notes -ErrorAction Stop | Out-Null
$file = Join-Path $notes "plan.txt"
$previous = $env:KAKIKAKE_HOME
try {
    $env:KAKIKAKE_HOME = Join-Path $trial "history"
    [IO.File]::WriteAllLines($file, [string[]]@("予定", "集合は北口"))
    & $kk vault init $notes --device Windows --include-existing
    if ($LASTEXITCODE -ne 0) { throw "登録に失敗しました" }
    [IO.File]::WriteAllLines($file, [string[]]@("予定", "集合は南口"))
    & $kk --vault $notes scan
    if ($LASTEXITCODE -ne 0) { throw "記録に失敗しました" }
    & $kk --vault $notes log
    $result = & $kk --vault $notes search "北口" --history --json | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or !$result.items[0].ref) { throw "以前のバージョンが見つかりません" }
    & $kk --vault $notes show $result.items[0].ref --lines 2-2
} finally {
    $env:KAKIKAKE_HOME = $previous
}
```

## Mac・WSL Ubuntu

Python 3 と bash または zsh を使い、外側のかっこも含めて実行します。`kk` には開発ビルドの絶対パスも指定できます。履歴を扱うローカルキーはこの利用者が読めるファイルです。

```sh
(
  set -eu
  umask 077
  kk=kakikake
  parent=$(cd -P -- "${TMPDIR:-/tmp}" && pwd -P)
  trial=$(mktemp -d "$parent/kk-notes.XXXXXXXX")
  printf '%s\n' "$trial"
  export KAKIKAKE_HOME="$trial/history"
  notes="$trial/notes"
  mkdir "$notes"
  printf '予定\n集合は北口\n' > "$notes/plan.txt"
  "$kk" vault init "$notes" --device "$(uname -s)" --include-existing
  printf '予定\n集合は南口\n' > "$notes/plan.txt"
  "$kk" --vault "$notes" scan
  "$kk" --vault "$notes" log
  result=$("$kk" --vault "$notes" search "北口" --history --json)
  ref=$(printf '%s' "$result" | python3 -I -B -c 'import json,sys; print(json.load(sys.stdin)["items"][0]["ref"])')
  "$kk" --vault "$notes" show "$ref" --lines 2-2
)
```

再び履歴を開く場合は、表示された試験場所の `history` を `KAKIKAKE_HOME` に、`notes` を `--vault` に指定します。初回利用者向けの案内は[初めて使う](../../guide/first-use-ja.md)にあります。
