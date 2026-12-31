//! Assemble the license texts from the exact crates and toolchain used for release.
use super::{Assets, Roles, Source, TARGETS, build::output, digest, root};
use anyhow::{Context, Result, ensure};
use flate2::read::GzDecoder;
use html5gum::{Token, Tokenizer};
use regex::{Regex, bytes::Regex as Bytes};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    sync::LazyLock,
};

static NAMED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^(?:licen[cs]es?|copyright|copying|authors|notices?|patents?|unlicense|",
        r"credits|attributions?|third[-_ ]party[-_ ]notices?)(?:[._ -].*)?$",
    ))
    .unwrap()
});
static MARK: LazyLock<Bytes> = LazyLock::new(|| {
    Bytes::new(concat!(
        r"(?i-u)copyright\b|public domain|SPDX-license-identifier|",
        r"permission (?:is hereby|to use)|redistribution and use|",
        r"all rights reserved|licensed under|(?:^| )\(c\) [12]\d{3}",
    ))
    .unwrap()
});
static COMMENT: LazyLock<Bytes> = LazyLock::new(|| {
    Bytes::new(concat!(
        r"(?ms-u)^[ \t]*/\*.*?\*/|(?:^[ \t]*",
        r"(?://|#+(?:[ \t]|$)|@[ \t]|;[ \t]|[Rr][Ee][Mm] )[^\n]*(?:\n|$))+",
    ))
    .unwrap()
});
static SQLITE_END: LazyLock<Bytes> = LazyLock::new(|| Bytes::new(r"(?m)^\*{8,}").unwrap());
static SQLITE_VERSION: LazyLock<Bytes> =
    LazyLock::new(|| Bytes::new(r#"#define SQLITE_VERSION\s+"3\.55\.0""#).unwrap());

fn no_files(key: &str) -> bool {
    matches!(
        key,
        "objc2-core-foundation-0.3.2" | "objc2-core-services-0.3.2"
    )
}

fn prose(key: &str, path: &str) -> Option<(usize, usize)> {
    if path == "CONTRIBUTING.md" && key == "ureq-3.6.1" {
        return Some((1, 12));
    }
    if path != "README.md" {
        return None;
    }
    Some(match key {
        "inotify-0.11.5" => (121, 135),
        "inotify-sys-0.1.8" => (6, 20),
        "notify-8.2.2" => (38, 44),
        "notify-types-2.3.1" => (54, 60),
        "regex-1.13.2" => (326, 339),
        "rusqlite-0.44.0" | "libsqlite3-sys-0.41.0" => (253, 261),
        "rand_core-0.6.4" => (75, 81),
        "rustls-webpki-0.103.17" => (68, 72),
        "aws-lc-rs-1.20.0" => (267, 269),
        _ if no_files(key) => (4, 4),
        _ => return None,
    })
}

fn comments(key: &str, path: &str, data: &[u8], extra: &mut Assets) -> Result<()> {
    if let Some((first, last)) = prose(key, path) {
        let lines: Vec<_> = data
            .split_inclusive(|&b| b == b'\n')
            .skip(first - 1)
            .take(last - first + 1)
            .collect();
        ensure!(
            lines.len() == last - first + 1,
            "notice lines changed for {key}"
        );
        extra.insert(format!("{path} lines {first}-{last}"), lines.concat());
    }
    let sqlite = key.starts_with("libsqlite3-sys-");
    // SQLCipher is not the selected SQLite implementation.
    if no_files(key)
        || (sqlite && !path.starts_with("sqlite3/"))
        || data.contains(&0)
        || !MARK.is_match(data)
    {
        return Ok(());
    }
    for m in COMMENT.find_iter(data) {
        let mut block = m.as_bytes();
        if !MARK.is_match(block) {
            continue;
        }
        if sqlite && let Some(end) = SQLITE_END.find(block) {
            ensure!(
                !MARK.is_match(&block[end.start()..]),
                "SQLite header changed"
            );
            block = &block[..end.start()];
        }
        extra.insert(format!("{path} byte {}", m.start()), block.to_vec());
    }
    Ok(())
}

#[derive(Deserialize)]
struct Package {
    name: String,
    version: String,
    source: Option<String>,
    checksum: Option<String>,
    license: Option<String>,
}
#[derive(Deserialize)]
struct Lock {
    package: Vec<Package>,
}
#[derive(Deserialize)]
struct Manifest {
    package: Package,
}

fn lock(path: &Path) -> Result<BTreeMap<String, Package>> {
    let lock: Lock = toml::from_str(&fs::read_to_string(path)?)?;
    Ok(lock
        .package
        .into_iter()
        .map(|p| (format!("{}-{}", p.name, p.version), p))
        .collect())
}

fn crate_material(key: &str, package: &Package, cache: &Path) -> Result<(String, Assets, Assets)> {
    ensure!(
        package.source.as_deref() == Some("registry+https://github.com/rust-lang/crates.io-index"),
        "expected locked crates.io dependency"
    );
    let blob = fs::read(cache.join(format!("{key}.crate")))?;
    ensure!(
        Some(digest(&blob)) == package.checksum,
        "SHA-256 mismatch for {key}"
    );
    let mut docs = Assets::new();
    let mut extra = Assets::new();
    let mut manifest = None;
    let mut archive = tar::Archive::new(GzDecoder::new(&blob[..]));
    for entry in archive.entries()? {
        let mut item = entry?;
        if !item.header().entry_type().is_file() {
            continue;
        }
        let filename = String::from_utf8(item.path_bytes().into_owned())?;
        let name = filename
            .strip_prefix(&format!("{key}/"))
            .context("unexpected archive prefix")?;
        let mut data = vec![];
        item.read_to_end(&mut data)?;
        if name == "Cargo.toml" {
            manifest = Some(toml::from_str::<Manifest>(std::str::from_utf8(&data)?)?.package);
        } else if NAMED.is_match(name.rsplit('/').next().unwrap()) {
            docs.insert(name.into(), data);
            continue;
        } else {
            comments(key, name, &data, &mut extra)?;
        }
        match name {
            "sqlite3/sqlite3.c" => ensure!(SQLITE_VERSION.is_match(&data), "SQLite"),
            "aws-lc/include/openssl/base.h" => ensure!(
                std::str::from_utf8(&data)?
                    .contains(r#"#define AWSLC_VERSION_NUMBER_STRING "5.16.0""#),
                "AWS-LC"
            ),
            "tzname.rs" if key == "jiff-tzdb-0.1.10" => ensure!(
                std::str::from_utf8(&data)?.contains(r#"Some(r"2026f")"#),
                "tzdb"
            ),
            _ => {}
        }
    }
    let m = manifest.context("missing crate manifest")?;
    ensure!(
        m.name == package.name && m.version == package.version,
        "package version"
    );
    ensure!(
        docs.is_empty() == no_files(key),
        "unexpected notice file inventory for {key}"
    );
    let id = m.license.context("missing license")?;
    if no_files(key) {
        ensure!(id == "Zlib OR Apache-2.0 OR MIT", "objc2 metadata");
    }
    Ok((id, docs, extra))
}

fn plain_html(html: &str) -> Result<Vec<u8>> {
    let mut result = vec![];
    let mut links = vec![];
    let mut pre = 0;
    for token in Tokenizer::new(html) {
        match token? {
            Token::StartTag(t) => match t.name.0.as_slice() {
                b"a" => links.push(
                    t.attributes
                        .into_iter()
                        .find(|(k, _)| k.0 == b"href")
                        .context("missing href")?
                        .1
                        .value
                        .0,
                ),
                b"pre" => pre += 1,
                b"p" | b"li" | b"div" | b"h1" | b"h2" | b"h3" | b"summary" => result.push(b'\n'),
                _ => {}
            },
            Token::EndTag(t) => match t.name.0.as_slice() {
                b"a" => {
                    result.extend(b" <");
                    result.extend(links.pop().context("unmatched link")?);
                    result.push(b'>');
                }
                b"pre" | b"p" | b"h1" | b"h2" | b"h3" | b"summary" => result.push(b'\n'),
                _ => {}
            },
            Token::String(s) => result.extend(s.value.0),
            _ => {}
        }
    }
    ensure!(pre > 0 && links.is_empty(), "Rust library notices");
    Ok(result)
}

fn rust_material(sysroot: &Path) -> Result<Assets> {
    let mut records = Assets::new();
    let html = "share/doc/rust/COPYRIGHT-library.html";
    records.insert(
        format!("{html} (plain text with link targets)"),
        plain_html(&fs::read_to_string(sysroot.join(html))?)?,
    );
    for entry in fs::read_dir(sysroot.join("share/doc/rust/licenses"))? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "txt") {
            records.insert(
                path.strip_prefix(sysroot)?
                    .to_str()
                    .context("license path")?
                    .replace('\\', "/"),
                fs::read(path)?,
            );
        }
    }
    let src = sysroot.join("lib/rustlib/src/rust");
    let names = lock(&src.join("library/Cargo.lock"))?;
    for entry in walkdir::WalkDir::new(src.join("library")) {
        let entry = entry?;
        if entry.file_type().is_file()
            && NAMED.is_match(entry.file_name().to_str().context("license name")?)
        {
            let path = entry
                .path()
                .strip_prefix(&src)?
                .to_str()
                .context("license path")?
                .replace('\\', "/");
            if let Some(relative) = path.strip_prefix("library/vendor/") {
                ensure!(
                    names.contains_key(relative.split('/').next().unwrap()),
                    "rust-src vendor not in lock"
                );
            }
            records.insert(format!("rust-src/{path}"), fs::read(entry.path())?);
        }
    }
    let unwind = "src/llvm-project/libunwind/LICENSE.TXT";
    records.insert(format!("rust-src/{unwind}"), fs::read(src.join(unwind))?);
    Ok(records)
}

#[derive(Default)]
struct Texts {
    ids: BTreeMap<Vec<u8>, usize>,
    total: usize,
}

impl Texts {
    fn add(&mut self, bytes: Vec<u8>) -> Result<String> {
        std::str::from_utf8(&bytes)?;
        ensure!(!bytes.is_empty() && !bytes.contains(&0), "invalid notice");
        let next = self.ids.len() + 1;
        let id = self.ids.entry(bytes).or_insert(next);
        Ok(format!("T{id:04}"))
    }

    fn index(&mut self, lines: &mut Vec<String>, items: Assets) -> Result<()> {
        for (name, data) in items {
            lines.push(format!("    {}  {name}", self.add(data)?));
            self.total += 1;
        }
        Ok(())
    }
}

pub(super) fn render(source: &Source, binaries: &Assets, roles: &Roles) -> Result<Vec<u8>> {
    let locked = lock(&root().join("Cargo.lock"))?;
    let home = env::home_dir().context("home directory")?;
    let cache = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".cargo"))
        .join("registry/cache/index.crates.io-1949cf8c6b5b557f");
    let rust = rust_material(Path::new(&output("rustc", &["--print", "sysroot"])?))?;
    let mut lines = vec![
        format!("Kakikake {}   |   THIRD-PARTY NOTICES", source.version),
        format!("Commit {}", source.commit),
        format!("Cargo.lock SHA-256 {}", source.lock),
        String::new(),
        "1. Targets and executable SHA-256 digests".into(),
    ];
    for target in TARGETS {
        lines.push(format!(
            "{}  {}  {}",
            target.code,
            target.triple,
            digest(&binaries[target.suffix])
        ));
    }
    lines.extend(
        [
            "",
            "2. Reading the index",
            "N marks a normal dependency, B a build-only dependency and a dash an unused dependency.",
            "T identifiers refer to texts at the end. Identical texts share one entry.",
            "",
            "3. Bundled libraries",
            "See libsqlite3-sys for SQLite and aws-lc-sys for AWS-LC.",
            "",
            "4. Application dependencies",
        ]
        .map(String::from),
    );
    let mut texts = Texts::default();
    let common = texts.add(
        rust.get("share/doc/rust/licenses/Apache-2.0.txt")
            .context("Apache license")?
            .clone(),
    )?;
    for (key, targets) in roles {
        let p = locked
            .get(key)
            .with_context(|| format!("unlocked crate {key}"))?;
        let (license, docs, extra) =
            crate_material(key, p, &cache).with_context(|| format!("notices for {key}"))?;
        let role = TARGETS
            .map(|t| format!("{}={}", t.code, targets.get(&t.code).unwrap_or(&'-')))
            .join("  ");
        lines.extend([
            String::new(),
            format!("{key}    {role}"),
            format!("    {license}"),
            format!("    https://crates.io/crates/{}/{}", p.name, p.version),
            format!(
                "    .crate SHA-256   {}",
                p.checksum.as_deref().context("checksum")?
            ),
        ]);
        texts.index(&mut lines, docs)?;
        if no_files(key) {
            lines.push(format!(
                "    {common}  Apache-2.0 (declared option, common text from Rust)"
            ));
            lines.push(
                "    No separate license file in this crate. See Cargo.toml and README.md.".into(),
            );
        }
        texts.index(&mut lines, extra)?;
    }
    lines.extend([
        String::new(),
        "5. Rust standard library".into(),
        format!("Rust {}   {}", source.rust, source.rustc),
        String::new(),
    ]);
    texts.index(&mut lines, rust)?;
    lines.extend(["", "6. 表示本文", ""].map(String::from));
    let mut output = lines.join("\n").into_bytes();
    let mut sorted: Vec<_> = texts.ids.into_iter().collect();
    sorted.sort_by_key(|(_, id)| *id);
    println!(
        "Verified {} packages, {} records, {} unique texts",
        roles.len(),
        texts.total,
        sorted.len()
    );
    for (data, id) in sorted {
        output.extend(
            format!(
                "\n===== T{id:04}    {} bytes    SHA-256 {} =====\n",
                data.len(),
                digest(&data)
            )
            .as_bytes(),
        );
        output.extend(data);
        output.push(b'\n');
    }
    let text = std::str::from_utf8(&output)?;
    for marker in [
        r"\Users\",
        "/Users/",
        "/home/",
        r"\AppData\",
        ".cargo/registry/",
        root().to_str().context("source path")?,
        home.to_str().context("home path")?,
    ] {
        ensure!(
            !text.contains(marker),
            "possible local build path in notices"
        );
    }
    Ok(output)
}
