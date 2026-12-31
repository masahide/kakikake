mod archive;
mod build;
mod notices;
mod scripts;
#[cfg(test)]
mod tests;

use crate::files::{check_path, digest, names, read, write_new};
use crate::root;
use anyhow::{Context, Result, ensure};
pub use build::build;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy)]
struct Target {
    triple: &'static str,
    code: char,
    exe: &'static str,
    suffix: &'static str,
}
const WINDOWS: Target = Target {
    triple: "x86_64-pc-windows-msvc",
    code: 'W',
    exe: "kakikake.exe",
    suffix: "windows-x64.zip",
};
const LINUX: Target = Target {
    triple: "x86_64-unknown-linux-gnu",
    code: 'U',
    exe: "kakikake",
    suffix: "ubuntu-x86_64.tar.gz",
};
const MACOS: Target = Target {
    triple: "aarch64-apple-darwin",
    code: 'M',
    exe: "kakikake",
    suffix: "macos-arm64.tar.gz",
};
const TARGETS: [Target; 3] = [WINDOWS, LINUX, MACOS];
const SCRIPTS: [&str; 4] = ["install.ps1", "uninstall.ps1", "install.sh", "uninstall.sh"];
const MANIFEST: &str = "SHA256SUMS";
const BASE: &str = "https://github.com/masahide/kakikake/releases/download/";

impl Target {
    fn windows(self) -> bool {
        self.code == 'W'
    }
    fn filename(self, version: &str) -> String {
        format!("kakikake-{version}-{}", self.suffix)
    }
    fn check_binary(self, b: &[u8]) -> Result<()> {
        let valid = match self.code {
            'W' if b.len() >= 64 && b.starts_with(b"MZ") => {
                let offset = u32::from_le_bytes(b[60..64].try_into()?) as usize;
                b.get(offset..)
                    .is_some_and(|p| p.starts_with(b"PE\0\0\x64\x86"))
            }
            'U' => b.starts_with(b"\x7fELF\x02\x01") && b.get(18..20) == Some(&b"\x3e\0"[..]),
            'M' => b.len() >= 20 && b.starts_with(b"\xcf\xfa\xed\xfe\x0c\0\0\x01"),
            _ => false,
        };
        ensure!(valid, "expected {} executable", self.triple);
        Ok(())
    }
}

#[cfg(any(windows, test))]
pub fn windows_executable(bytes: &[u8]) -> Result<Vec<u8>> {
    let [binary, ..] = archive::unpack(WINDOWS, bytes)?;
    WINDOWS.check_binary(&binary)?;
    Ok(binary)
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, Clone)]
struct Source {
    version: String,
    commit: String,
    rustc: String,
    rust: String,
    lock: String,
}

#[derive(Serialize, Deserialize)]
struct Build {
    #[serde(flatten)]
    source: Source,
    target: String,
    sha256: String,
    dependencies: BTreeMap<String, char>,
}

type Assets = BTreeMap<String, Vec<u8>>;
type Roles = BTreeMap<String, BTreeMap<char, char>>;

fn check_version(version: &str) -> Result<()> {
    let n = "(?:0|[1-9][0-9]*)";
    ensure!(
        version.len() <= 64
            && Regex::new(&format!(r"^v{n}\.{n}\.{n}(?:-[a-z][a-z0-9]*(?:\.{n})?)?$"))?
                .is_match(version),
        "expected a version such as v0.1.0-preview.4 or v1.0.0"
    );
    Ok(())
}

fn checksums(assets: &Assets) -> Vec<u8> {
    assets
        .iter()
        .map(|(name, data)| format!("{}  {name}\n", digest(data)))
        .collect::<String>()
        .into_bytes()
}

fn read_builds(folder: &Path, source: &Source) -> Result<(Assets, Roles)> {
    let mut binaries = Assets::new();
    let mut roles = Roles::new();
    for target in TARGETS {
        let triple = target.triple;
        let dir = folder.join(format!("build-{triple}"));
        check_path(&dir, true)?;
        let build: Build = serde_json::from_slice(&read(&dir.join("build.json"))?)?;
        ensure!(
            build.target == triple && &build.source == source,
            "different source, toolchain, version or target in {triple}"
        );
        let binary = read(&dir.join(target.exe))?;
        ensure!(
            build.sha256 == digest(&binary),
            "executable changed for {triple}"
        );
        target.check_binary(&binary)?;
        binaries.insert(target.suffix.to_string(), binary);
        ensure!(!build.dependencies.is_empty(), "empty dependency graph");
        for (key, role) in build.dependencies {
            ensure!(matches!(role, 'N' | 'B'), "invalid dependency role");
            roles.entry(key).or_default().insert(target.code, role);
        }
    }
    Ok((binaries, roles))
}

fn guides(source: &Source) -> Result<[Vec<u8>; 2]> {
    let base = format!(
        "https://github.com/masahide/kakikake/blob/{}/docs/guide",
        source.commit
    );
    let guide = |name: &str, help: &str, label: &str, alternate: &str| -> Result<Vec<u8>> {
        let help = fs::read_to_string(root().join("src/live").join(help))?.replace("\r\n", "\n");
        Ok(format!(
            "# Kakikake {}\n\n[{label}]({base}/{name}) · {alternate}\n\n```text\n{}\n```\n",
            source.version,
            help.trim()
        )
        .into_bytes())
    };
    Ok([
        guide(
            archive::GUIDE_EN,
            "help.txt",
            "User guide",
            "[日本語](./README-ja.md)",
        )?,
        guide(
            archive::GUIDE_JA,
            "help-ja.txt",
            "ユーザーガイド",
            "[English](./README.md)",
        )?,
    ])
}

fn assemble(source: &Source, binaries: &Assets, notices: &[u8]) -> Result<Assets> {
    let manuals = guides(source)?;
    let version = &source.version;
    let mut assets = Assets::new();
    for target in TARGETS {
        let bytes = archive::pack(
            target,
            [&binaries[target.suffix], &manuals[0], &manuals[1], notices],
        )?;
        let limit = if target.windows() {
            6 * 1024 * 1024
        } else {
            7_000_000
        };
        ensure!(
            bytes.len() <= limit,
            "archive exceeds installer download limit for {}",
            target.suffix
        );
        assets.insert(target.filename(version), bytes);
    }
    let scripts = scripts::render(version, binaries, &assets, &manuals, notices)?;
    assets.extend(scripts);
    assets.insert(MANIFEST.to_owned(), checksums(&assets));
    Ok(assets)
}

pub fn package(inputs: &Path, output: &Path) -> Result<()> {
    let source = build::source_info()?;
    let (binaries, roles) = read_builds(inputs, &source)?;
    let notices = notices::render(&source, &binaries, &roles)?;
    let files = assemble(&source, &binaries, &notices)?;
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(output).with_context(|| output.display().to_string())?;
    for (name, data) in &files {
        write_new(&output.join(name), data)?;
        println!("{}  {name}", digest(data));
    }
    Distribution {
        dir: output.to_owned(),
        version: source.version,
        manifest_sha256: digest(&files[MANIFEST]),
    }
    .verify()
}

#[derive(clap::Args, Clone)]
pub struct Distribution {
    #[arg(long = "verify-dir", alias = "release-dir")]
    pub dir: PathBuf,
    #[arg(long)]
    pub version: String,
    #[arg(long)]
    pub manifest_sha256: String,
}

impl Distribution {
    pub fn verify(&self) -> Result<()> {
        let version = &self.version;
        check_version(version)?;
        check_path(&self.dir, true)?;
        let expected = SCRIPTS
            .map(String::from)
            .into_iter()
            .chain(TARGETS.map(|t| t.filename(version)))
            .chain([MANIFEST.to_owned()])
            .collect();
        ensure!(
            names(&self.dir)? == expected,
            "expected exactly the eight release files"
        );
        let manifest = read(&self.dir.join(MANIFEST))?;
        ensure!(
            digest(&manifest).eq_ignore_ascii_case(&self.manifest_sha256),
            "unexpected SHA256SUMS digest"
        );
        let mut assets = Assets::new();
        for name in expected {
            if name != MANIFEST {
                assets.insert(name.clone(), read(&self.dir.join(name))?);
            }
        }
        ensure!(
            checksums(&assets) == manifest,
            "invalid SHA256SUMS or changed release files"
        );
        let mut common = None;
        for target in TARGETS {
            let name = target.filename(version);
            let bytes = &assets[&name];
            let [binary, english, japanese, notices] =
                archive::unpack(target, bytes).with_context(|| name.clone())?;
            target.check_binary(&binary)?;
            let texts = [digest(&english), digest(&japanese), digest(&notices)];
            ensure!(
                common.as_ref().is_none_or(|v| v == &texts),
                "different guide or notices"
            );
            let mut fields = vec![digest(&binary)];
            fields.extend(texts.iter().cloned());
            common = Some(texts);
            let windows = target.windows();
            fields.push(if windows {
                format!("$version = '{version}'")
            } else {
                format!("version={version}\n")
            });
            let path = if windows {
                format!("{version}/{name}")
            } else {
                "$version/$asset".into()
            };
            let download = [
                format!("{BASE}{path}"),
                target.suffix.to_string(),
                digest(bytes),
            ];
            for script in SCRIPTS
                .into_iter()
                .filter(|s| s.ends_with(".ps1") == windows)
            {
                let text = std::str::from_utf8(&assets[script])?;
                ensure!(
                    !text.contains('\r')
                        && fields.iter().all(|s| text.contains(s))
                        && (!script.starts_with("install.")
                            || download.iter().all(|s| text.contains(s))),
                    "check {script}"
                );
            }
        }
        println!("Verified all eight release files and archive contents.");
        Ok(())
    }
}
