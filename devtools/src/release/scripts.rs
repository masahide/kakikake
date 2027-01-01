use super::{Assets, BASE, LINUX, MACOS, WINDOWS, digest};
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

pub(super) fn render(version: &str, binaries: &Assets, archives: &Assets) -> Result<Assets> {
    super::check_version(version)?;
    let mut result = Assets::new();
    for (name, template, targets) in [
        (
            "install.ps1",
            include_str!("../../../install.ps1"),
            &[("WINDOWS", WINDOWS)][..],
        ),
        (
            "install.sh",
            include_str!("../../../install.sh"),
            &[("LINUX", LINUX), ("MACOS", MACOS)][..],
        ),
    ] {
        let mut script = template.replace("\r\n", "\n");
        replace_one(&mut script, "@VERSION@", version)?;
        for (platform, target) in targets {
            let archive = target.filename(version);
            for (key, value) in [
                ("URL", format!("{BASE}{version}/{archive}")),
                ("ARCHIVE", digest(&archives[&archive])),
                ("BINARY", digest(&binaries[target.suffix])),
            ] {
                replace_one(&mut script, &format!("@{platform}_{key}@"), &value)?;
            }
        }
        result.insert(name.to_owned(), script.into_bytes());
    }
    Ok(result)
}
