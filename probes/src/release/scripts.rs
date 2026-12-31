use super::{
    Assets, BASE, LINUX, MACOS, SCRIPTS, WINDOWS,
    archive::{GUIDE_JA, NOTICES},
    digest, read, root,
};
use anyhow::{Result, ensure};
use regex::{NoExpand, Regex};

pub(super) fn replace_one(script: &mut String, pattern: &str, replacement: &str) -> Result<()> {
    let re = Regex::new(&format!("(?m){pattern}"))?;
    ensure!(
        re.find_iter(script).count() == 1,
        "missing or duplicate installer setting {pattern}"
    );
    *script = re.replace(script, NoExpand(replacement)).into_owned();
    Ok(())
}

pub(super) fn render(
    version: &str,
    binaries: &Assets,
    archives: &Assets,
    manuals: &[Vec<u8>; 2],
    licenses: &[u8],
) -> Result<Assets> {
    let mut result = Assets::new();
    // One row per published stable release. Windows exe, notices, JA/EN guides,
    // then archive and executable for Linux and macOS. A dash means no EN guide.
    let previous = include_str!("previous.txt").replace("\r\n", "\n");
    let row = Regex::new(
        r"^v[0-9]+\.[0-9]+\.[0-9]+( [0-9a-f]{64}){3} (-|[0-9a-f]{64})( [0-9a-f]{64}){4}$",
    )?;
    let mut seen = std::collections::HashSet::new();
    for line in previous.lines() {
        ensure!(
            row.is_match(line) && seen.insert(line.split(' ').next().unwrap()),
            "invalid previous release metadata"
        );
    }
    for name in SCRIPTS {
        let mut script = String::from_utf8(read(&root().join(name))?)?;
        ensure!(!script.contains('\r'), "expected LF in {name}");
        replace_one(&mut script, "^# Previous release hashes$", previous.trim())?;
        if name.ends_with(".ps1") {
            replace_one(
                &mut script,
                r"^    \$version = '[^']+'$",
                &format!("    $version = '{version}'"),
            )?;
            replace_one(
                &mut script,
                r"^    \$englishGuideHash = ''$",
                &format!("    $englishGuideHash = '{}'", digest(&manuals[0])),
            )?;
            for (key, data) in [
                (GUIDE_JA, manuals[1].as_slice()),
                (NOTICES, licenses),
                (WINDOWS.exe, &binaries[WINDOWS.suffix]),
            ] {
                replace_one(
                    &mut script,
                    &format!("^        '{}' = '[0-9a-f]{{64}}'$", regex::escape(key)),
                    &format!("        '{key}' = '{}'", digest(data)),
                )?;
            }
            if name == "install.ps1" {
                let archive = WINDOWS.filename(version);
                replace_one(
                    &mut script,
                    r"^    \$archiveHash = '[0-9a-f]{64}'$",
                    &format!("    $archiveHash = '{}'", digest(&archives[&archive])),
                )?;
                replace_one(
                    &mut script,
                    r"^            \$uri = \[uri\]'[^']+'$",
                    &format!("            $uri = [uri]'{BASE}{version}/{archive}'"),
                )?;
            }
        } else {
            replace_one(
                &mut script,
                r"^version=v[^\n]+$",
                &format!("version={version}"),
            )?;
            replace_one(
                &mut script,
                "^guide_en_sha=$",
                &format!("guide_en_sha={}", digest(&manuals[0])),
            )?;
            for (key, data) in [("notice_sha", licenses), ("guide_sha", &manuals[1])] {
                replace_one(
                    &mut script,
                    &format!("^{key}=[0-9a-f]{{64}}$"),
                    &format!("{key}={}", digest(data)),
                )?;
            }
            for t in [LINUX, MACOS] {
                let asset = format!("            asset=kakikake-$version-{}", t.suffix);
                replace_one(
                    &mut script,
                    &format!(
                        "^{}\n            archive_sha=[0-9a-f]{{64}}\n            binary_sha=[0-9a-f]{{64}}$",
                        regex::escape(&asset)
                    ),
                    &format!(
                        "{asset}\n            archive_sha={}\n            binary_sha={}",
                        digest(&archives[&t.filename(version)]),
                        digest(&binaries[t.suffix])
                    ),
                )?;
            }
            if name == "install.sh" {
                ensure!(
                    script.contains(&format!("url={BASE}$version/$asset")),
                    "unexpected download URL"
                );
            }
        }
        result.insert(name.to_string(), script.into_bytes());
    }
    Ok(result)
}
