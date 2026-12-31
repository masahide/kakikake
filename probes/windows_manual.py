"""配布用の実行ファイルで、開発用の手順を2種類の文字コードで試す。"""
import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess
import tempfile
import zipfile


def require(value, label):
    if not value:
        raise RuntimeError(label)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def run(exe, guide, codepage, watch_guide):
    commands = re.findall(r"```powershell\r?\n(.*?)\r?\n```", guide.decode("utf-8"), re.S)
    require(len(commands) == (3 if watch_guide else 6), "手順数")
    with tempfile.TemporaryDirectory(prefix="kk-doc-") as name:
        trial = Path(name)
        (trial / "kakikake.exe").write_bytes(exe)
        script = trial / "manual.ps1"
        header = f"""
$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
[Console]::OutputEncoding = [Text.Encoding]::GetEncoding({codepage})
"""
        footer = f"""
if ([Console]::OutputEncoding.CodePage -ne {codepage}) {{ throw "console changed" }}
if ($env:KAKIKAKE_HOME -cne (Join-Path $env:TEMP "unused")) {{ throw "home changed" }}
if ($watch.running -ne $false -or $stopped.final_scan_complete -ne $true) {{ throw "stop" }}
if (!$first -or !$last -or $first -eq $last) {{ throw "version identifiers" }}
if ($before -cne "川沿いを歩いた" -or $after -cne "川沿いを歩いた`n橋のそばで白い鳥を見た") {{ throw "records" }}
if ([IO.File]::ReadAllText($memo) -cne $after) {{ throw "original" }}
Write-Output "manual-ok-{codepage}"
""" if watch_guide else f"""
if ([Console]::OutputEncoding.CodePage -ne {codepage}) {{ throw "console changed" }}
if ($plan.to -cne $out -or $backup.to -cne $archive) {{ throw "path changed" }}
if ($plan.items.Count -ne 2 -or $backup.items.Count -ne 2) {{ throw "versions" }}
if ($plan.items[0].path -cne "献立.md") {{ throw "file name" }}
if ([IO.File]::ReadAllText($one) -cne "昨日の案はスープ") {{ throw "first" }}
if ([IO.File]::ReadAllText((Join-Path $copy "献立.md")) -cne "昨日の案はスープ`n今日の追記はパン") {{ throw "latest" }}
Write-Output "manual-ok-{codepage}"
"""
        script.write_text(header + "\n".join(commands) + footer, encoding="utf-8")
        env = {k: os.environ[k] for k in ("PATH", "PATHEXT", "WINDIR", "SystemRoot",
                                          "SystemDrive", "COMSPEC", "ProgramFiles")
               if k in os.environ}
        env.update(TEMP=name, TMP=name, HOME=name, USERPROFILE=name,
                   KAKIKAKE_HOME=str(trial / "unused"), POWERSHELL_TELEMETRY_OPTOUT="1")
        result = subprocess.run(
            ["pwsh", "-NoProfile", "-NonInteractive", "-File", script], env=env,
            cwd=trial, capture_output=True, timeout=120, creationflags=subprocess.CREATE_NO_WINDOW)
        require(result.returncode == 0 and not result.stderr and
                f"manual-ok-{codepage}".encode() in result.stdout, f"手順失敗 CP{codepage}")
        require(not (trial / "unused").exists(), "別のデータフォルダに書き込んだ")
        require((trial / "kakikake.exe").read_bytes() == exe, "実行ファイルの変化")
        print("PASS", codepage, len(commands), "blocks")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--sha256", required=True, help="照合済みで、実行してよいZIPのSHA-256")
    args = parser.parse_args()
    require(os.name == "nt", "Windows required")
    data = args.archive.read_bytes()
    require(sha(data) == args.sha256, "配布用ZIPの照合")
    from io import BytesIO
    with zipfile.ZipFile(BytesIO(data)) as z:
        require(sorted(z.namelist()) == ["README-ja.md", "THIRD-PARTY-NOTICES.txt", "kakikake.exe"], "ZIPの構成")
        exe = z.read("kakikake.exe")
    trials = Path(__file__).resolve().parents[1] / "docs/development/trials"
    for topic in ("windows-watch", "windows-maintenance"):
        guide = (trials / (topic + ".md")).read_bytes()
        for cp in (932, 65001):
            run(exe, guide, cp, topic == "windows-watch")
    require(args.archive.read_bytes() == data, "配布用ZIPの変化")


if __name__ == "__main__":
    main()
