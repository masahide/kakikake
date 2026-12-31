use super::Archive;
use crate::{cli, files::write_new, root};
use anyhow::{Result, ensure};
use regex::Regex;
use std::fs;

const WATCH: &str = r#"
if ($env:KAKIKAKE_HOME -cne (Join-Path $env:TEMP "unused")) { throw "home changed" }
if ($watch.running -ne $false -or $stopped.final_scan_complete -ne $true) { throw "stop" }
if (!$first -or !$last -or $first -eq $last) { throw "version identifiers" }
if ($before -cne "川沿いを歩いた" -or $after -cne "川沿いを歩いた`n橋のそばで白い鳥を見た") { throw "records" }
if ([IO.File]::ReadAllText($memo) -cne $after) { throw "original" }
"#;
const MAINTENANCE: &str = r#"
if ($plan.to -cne $out -or $backup.to -cne $archive) { throw "path changed" }
if ($plan.items.Count -ne 2 -or $backup.items.Count -ne 2) { throw "versions" }
if ($plan.items[0].path -cne "献立.md") { throw "file name" }
if ([IO.File]::ReadAllText($one) -cne "昨日の案はスープ") { throw "first" }
if ([IO.File]::ReadAllText((Join-Path $copy "献立.md")) -cne "昨日の案はスープ`n今日の追記はパン") { throw "latest" }
"#;

pub fn manual(zip: Archive) -> Result<()> {
    let exe = zip.binary()?;
    let blocks = Regex::new(r"(?s)```powershell\r?\n(.*?)\r?\n```")?;
    for (topic, count, checks) in [
        ("windows-watch", 3, WATCH),
        ("windows-maintenance", 6, MAINTENANCE),
    ] {
        let guide = fs::read_to_string(root().join(format!("docs/development/trials/{topic}.md")))?;
        let commands: Vec<_> = blocks
            .captures_iter(&guide)
            .map(|c| c[1].to_owned())
            .collect();
        ensure!(commands.len() == count, "{topic} guide block count");
        for cp in [932, 65001] {
            let tmp = cli::temp("kk-doc-")?;
            let base = tmp.path();
            let binary = base.join("kakikake.exe");
            write_new(&binary, &exe)?;
            let script = base.join("manual.ps1");
            let code = format!(
                r#"$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
[Console]::OutputEncoding = [Text.Encoding]::GetEncoding({cp})
{}
if ([Console]::OutputEncoding.CodePage -ne {cp}) {{ throw "console changed" }}
{checks}
Write-Output "manual-ok-{cp}"
"#,
                commands.join("\n")
            );
            write_new(&script, code.as_bytes())?;
            let unused = base.join("unused");
            let result = cli::run(
                cli::command("pwsh", base, true)
                    .args(["-NoProfile", "-NonInteractive", "-File"])
                    .arg(script)
                    .env("KAKIKAKE_HOME", &unused)
                    .env("POWERSHELL_TELEMETRY_OPTOUT", "1"),
                &[],
                120,
            )?;
            ensure!(
                result.status.success()
                    && result.stderr.is_empty()
                    && String::from_utf8_lossy(&result.stdout).contains(&format!("manual-ok-{cp}")),
                "{topic} CP{cp}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            ensure!(
                !unused.exists() && fs::read(binary)? == exe,
                "changed home or executable"
            );
            tmp.close()?;
            println!("PASS {topic} CP{cp} {count} blocks");
        }
    }
    ensure!(zip.binary()? == exe, "archive changed");
    Ok(())
}
