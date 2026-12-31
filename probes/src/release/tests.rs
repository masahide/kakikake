//! Inert executable headers only. Nothing from a download is launched.
use super::*;
use std::io::Cursor;
use tempfile::{TempDir, tempdir};

fn source() -> Source {
    Source {
        version: "v0.1.0-preview.10".into(),
        commit: "a".repeat(40),
        rustc: "b".repeat(40),
        rust: "1.101.0".into(),
        lock: "c".repeat(64),
    }
}
fn samples() -> Assets {
    let mut windows = vec![0; 64];
    windows[..2].copy_from_slice(b"MZ");
    windows[60] = 64;
    windows.extend(b"PE\0\0\x64\x86");
    let mut linux = vec![0; 20];
    linux[..6].copy_from_slice(b"\x7fELF\x02\x01");
    linux[18] = 62;
    let mut mac = vec![0; 20];
    mac[..8].copy_from_slice(b"\xcf\xfa\xed\xfe\x0c\0\0\x01");
    Assets::from([
        (WINDOWS.suffix.into(), windows),
        (LINUX.suffix.into(), linux),
        (MACOS.suffix.into(), mac),
    ])
}

#[test]
fn versions() {
    for v in ["v1.2.3", "v0.1.0-preview.4", "v0.1.0-ci.1", "v1.0.0-beta"] {
        assert!(check_version(v).is_ok());
    }
    for v in [
        "",
        "1.0.0",
        "v01.2.3",
        "v1.2.3\n",
        "v1.2.3-../test",
        "v1.2.3-$(date)",
        "v1.2.3-'x'",
        &format!("v1.2.3-{}", "a".repeat(65)),
    ] {
        assert!(check_version(v).is_err());
    }
}

#[test]
#[ignore = "requires cargo fetch --locked for the product and the rust-src component"]
fn full_notices() -> Result<()> {
    let mut roles = Roles::new();
    for t in TARGETS {
        for (key, role) in build::dependencies(t.triple)? {
            roles.entry(key).or_default().insert(t.code, role);
        }
    }
    let notices = notices::render(&source(), &samples(), &roles)?;
    let text = std::str::from_utf8(&notices)?;
    for key in roles.keys() {
        assert!(text.contains(key));
    }
    assert!(text.contains("rust-src/src/llvm-project/libunwind/LICENSE.TXT"));
    assert!(text.contains("COPYRIGHT-library.html"));
    assemble(&source(), &samples(), &notices)?;
    Ok(())
}

#[test]
fn native_inputs() -> Result<()> {
    let tmp = tempdir()?;
    let src = source();
    let binaries = samples();
    for t in TARGETS {
        let dir = tmp.path().join(format!("build-{}", t.triple));
        fs::create_dir(&dir)?;
        let data = &binaries[t.suffix];
        fs::write(dir.join(t.exe), data)?;
        let record = Build {
            source: src.clone(),
            target: t.triple.into(),
            sha256: digest(data),
            dependencies: BTreeMap::from([("lib-1".into(), 'N')]),
        };
        fs::write(dir.join("build.json"), serde_json::to_vec(&record)?)?;
    }
    let (files, roles) = read_builds(tmp.path(), &src)?;
    assert_eq!(files, binaries);
    assert_eq!(
        roles["lib-1"],
        BTreeMap::from([('W', 'N'), ('U', 'N'), ('M', 'N')])
    );
    let path = tmp
        .path()
        .join(format!("build-{}/build.json", MACOS.triple));
    let info: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    for key in [
        "version",
        "commit",
        "rustc",
        "rust",
        "lock",
        "target",
        "sha256",
        "dependencies",
    ] {
        let mut changed = info.clone();
        changed[key] = "".into();
        fs::write(&path, serde_json::to_vec(&changed)?)?;
        assert!(read_builds(tmp.path(), &src).is_err(), "{key}");
    }
    for value in [serde_json::json!({}), serde_json::json!({"lib-1":"?"})] {
        let mut changed = info.clone();
        changed["dependencies"] = value;
        fs::write(&path, serde_json::to_vec(&changed)?)?;
        assert!(read_builds(tmp.path(), &src).is_err());
    }
    fs::remove_file(path)?;
    assert!(read_builds(tmp.path(), &src).is_err());
    Ok(())
}

#[test]
fn architecture() {
    for t in TARGETS {
        for (suffix, binary) in samples() {
            assert_eq!(t.check_binary(&binary).is_ok(), suffix == t.suffix);
        }
    }
    let mut data = samples().remove(WINDOWS.suffix).unwrap();
    *data.last_mut().unwrap() = 0xaa;
    assert!(WINDOWS.check_binary(&data).is_err());
    data[60..64].fill(255);
    assert!(WINDOWS.check_binary(&data).is_err());
}

#[test]
fn archives_and_installers() -> Result<()> {
    let s = source();
    let binaries = samples();
    let mut files = assemble(&s, &binaries, b"license")?;
    assert_eq!(files.len(), 8);
    assert_eq!(files, assemble(&s, &binaries, b"license")?);
    assert_eq!(files.remove(MANIFEST).unwrap(), checksums(&files));
    let manuals = guides(&s)?;
    for (manual, name, help, alternate) in [
        (&manuals[0], "README.md", "help.txt", "README-ja.md"),
        (&manuals[1], "README-ja.md", "help-ja.txt", "README.md"),
    ] {
        let text = std::str::from_utf8(manual)?;
        assert!(text.contains(&s.version));
        assert!(text.contains(&format!("/blob/{}/docs/guide/{name}", s.commit)));
        assert!(text.contains(&format!("](./{alternate})")));
        let help = fs::read_to_string(root().join("src/live").join(help))?.replace("\r\n", "\n");
        assert!(text.contains(help.trim()));
    }
    for t in TARGETS {
        let name = t.filename(&s.version);
        let data = &files[&name];
        let contents = archive::unpack(t, data)?;
        assert_eq!(
            contents,
            [
                binaries[t.suffix].clone(),
                manuals[0].clone(),
                manuals[1].clone(),
                b"license".to_vec()
            ]
        );
        for op in ["install", "uninstall"] {
            let script = &files[&format!("{op}.{}", if t.windows() { "ps1" } else { "sh" })];
            let text = std::str::from_utf8(script)?;
            assert!(!text.contains('\r') && text.contains(&s.version));
            for f in &contents {
                assert!(text.contains(&digest(f)));
            }
            if !t.windows() {
                let settings = format!(
                    "asset=kakikake-$version-{}\n            archive_sha={}\n            binary_sha={}",
                    t.suffix,
                    digest(data),
                    digest(&contents[0])
                );
                assert!(text.contains(&settings));
            } else if op == "install" {
                assert!(text.contains(&format!("{BASE}{}/{name}'", s.version)));
                assert!(text.contains(&format!("$archiveHash = '{}'", digest(data))));
            }
        }
    }
    Ok(())
}

#[test]
fn reject_duplicate_and_missing_settings() {
    for text in ["", "setting\nsetting"] {
        assert!(scripts::replace_one(&mut text.to_owned(), "^setting$", "new").is_err());
    }
}

#[test]
fn reject_oversize() {
    assert!(
        assemble(&source(), &samples(), &vec![0; 16 * 1024 * 1024 + 1])
            .unwrap_err()
            .to_string()
            .contains("installer limit")
    );
}

struct Fixture {
    temp: TempDir,
    dist: Distribution,
    files: Assets,
}
impl Fixture {
    fn new() -> Result<Self> {
        let temp = tempdir()?;
        let dir = temp.path().join("download");
        fs::create_dir(&dir)?;
        let mut files = assemble(&source(), &samples(), b"license")?;
        let manifest_sha256 = digest(files.remove(MANIFEST).unwrap());
        let dist = Distribution {
            dir,
            version: source().version,
            manifest_sha256,
        };
        let fixture = Self { temp, dist, files };
        assert_eq!(
            fixture.write(&fixture.files)?.manifest_sha256,
            fixture.dist.manifest_sha256
        );
        Ok(fixture)
    }
    fn write(&self, files: &Assets) -> Result<Distribution> {
        for (name, bytes) in files {
            fs::write(self.dist.dir.join(name), bytes)?;
        }
        let manifest = checksums(files);
        fs::write(self.dist.dir.join(MANIFEST), &manifest)?;
        Ok(Distribution {
            manifest_sha256: digest(manifest),
            ..self.dist.clone()
        })
    }
    fn reject(&self, name: &str, bytes: Vec<u8>) -> Result<()> {
        let mut changed = self.files.clone();
        changed.insert(name.into(), bytes);
        assert!(self.write(&changed)?.verify().is_err(), "{name}");
        Ok(())
    }
}

#[test]
fn read_only_without_build_inputs() -> Result<()> {
    let f = Fixture::new()?;
    let snapshot = || -> Result<Vec<_>> {
        names(&f.dist.dir)?
            .into_iter()
            .map(|n| {
                let p = f.dist.dir.join(n);
                Ok((p.metadata()?.modified()?, fs::read(p)?))
            })
            .collect()
    };
    let before = snapshot()?;
    Distribution {
        manifest_sha256: f.dist.manifest_sha256.to_uppercase(),
        ..f.dist.clone()
    }
    .verify()?;
    assert_eq!(before, snapshot()?);
    assert!(
        Distribution {
            manifest_sha256: "0".repeat(64),
            ..f.dist
        }
        .verify()
        .is_err()
    );
    Ok(())
}

#[test]
fn missing_extra_and_alias() -> Result<()> {
    let f = Fixture::new()?;
    let path = f.dist.dir.join("install.sh");
    let alternate = f.dist.dir.join("install-copy.sh");
    let outside = f.temp.path().join("other");
    fs::rename(&path, &alternate)?;
    assert!(f.dist.verify().is_err());
    fs::rename(alternate, &outside)?;
    assert!(f.dist.verify().is_err());
    fs::rename(outside, path)?;
    fs::create_dir(f.dist.dir.join("extra"))?;
    assert!(f.dist.verify().is_err());
    Ok(())
}

#[test]
fn wrong_version() -> Result<()> {
    let f = Fixture::new()?;
    for v in ["v1.2.4", "../version"] {
        assert!(
            Distribution {
                version: v.into(),
                ..f.dist.clone()
            }
            .verify()
            .is_err()
        );
    }
    Ok(())
}

#[test]
fn latest_readme_and_pinned_scripts() -> Result<()> {
    let f = Fixture::new()?;
    for filename in [archive::GUIDE_EN, archive::GUIDE_JA] {
        let readme = fs::read_to_string(root().join(filename))?;
        for name in SCRIPTS {
            let url =
                format!("https://github.com/masahide/kakikake/releases/latest/download/{name}");
            assert!(!std::str::from_utf8(&f.files[name])?.contains("/releases/latest/"));
            let command = if name.ends_with(".sh") {
                format!("curl -fsSL {url} | sh")
            } else {
                format!("irm -UseBasicParsing {url} | iex")
            };
            assert!(
                readme.lines().any(|line| line == command),
                "{filename}: {command}"
            );
        }
    }
    f.dist.verify()
}

#[test]
fn script_fields() -> Result<()> {
    let f = Fixture::new()?;
    for name in ["install.sh", "install.ps1"] {
        for marker in ["https://github.com/", &f.dist.version] {
            f.reject(
                name,
                std::str::from_utf8(&f.files[name])?
                    .replace(marker, "wrong")
                    .into_bytes(),
            )?;
        }
    }
    Ok(())
}

#[test]
fn hard_links() -> Result<()> {
    let f = Fixture::new()?;
    match fs::hard_link(f.dist.dir.join("install.sh"), f.temp.path().join("other")) {
        Ok(()) => assert!(f.dist.verify().is_err()),
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!("hard links unavailable")
        }
        Err(err) => return Err(err.into()),
    }
    Ok(())
}

#[test]
fn file_and_directory_links() -> Result<()> {
    let f = Fixture::new()?;
    for directory in [true, false] {
        let target = if directory {
            f.dist.dir.clone()
        } else {
            f.dist.dir.join("install.sh")
        };
        let link = f.temp.path().join(if directory { "dir" } else { "file" });
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link)?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::{symlink_dir, symlink_file};
            let created = if directory {
                symlink_dir(&target, &link)
            } else {
                symlink_file(&target, &link)
            };
            if let Err(err) = created {
                if matches!(err.raw_os_error(), Some(1314 | 5)) {
                    continue;
                }
                return Err(err.into());
            }
        }
        assert!(check_path(&link, directory).is_err());
    }
    Ok(())
}

#[test]
fn changed_payloads() -> Result<()> {
    let f = Fixture::new()?;
    for (name, bytes) in &f.files {
        let path = f.dist.dir.join(name);
        fs::write(&path, [&bytes[..], b"x"].concat())?;
        assert!(f.dist.verify().is_err(), "{name}");
        fs::write(path, bytes)?;
    }
    Ok(())
}

#[test]
fn malformed_manifest_with_matching_digest() -> Result<()> {
    let f = Fixture::new()?;
    let path = f.dist.dir.join(MANIFEST);
    let data = fs::read_to_string(&path)?;
    for change in [
        data[..data.len() - 1].into(),
        format!("{data}{}\n", data.lines().next().unwrap()),
        data.replace("  ", " "),
        data.replace('\n', "\r\n"),
        data.replace("install.sh", "../install.sh"),
    ] {
        fs::write(&path, &change)?;
        assert!(
            Distribution {
                manifest_sha256: digest(change),
                ..f.dist.clone()
            }
            .verify()
            .is_err()
        );
    }
    fs::write(path, [255])?;
    assert!(
        Distribution {
            manifest_sha256: digest([255]),
            ..f.dist
        }
        .verify()
        .is_err()
    );
    Ok(())
}

#[test]
fn different_parts_even_with_new_manifest() -> Result<()> {
    let f = Fixture::new()?;
    for t in TARGETS {
        let name = t.filename(&f.dist.version);
        let parts = archive::unpack(t, &f.files[&name])?;
        for i in 0..parts.len() {
            let mut changed = parts.each_ref().map(Vec::as_slice);
            changed[i] = b"changed";
            f.reject(&name, archive::pack(t, changed)?)?;
        }
    }
    for name in SCRIPTS {
        f.reject(name, b"changed".to_vec())?;
    }
    Ok(())
}

#[test]
fn windows_tests_require_complete_zip() -> Result<()> {
    use std::io::Write;
    let f = Fixture::new()?;
    let data = &f.files[&WINDOWS.filename(&f.dist.version)];
    assert_eq!(windows_executable(data)?, samples()[WINDOWS.suffix]);
    let members = [
        WINDOWS.exe,
        archive::GUIDE_EN,
        archive::GUIDE_JA,
        archive::NOTICES,
    ];
    let contents = archive::unpack(WINDOWS, data)?;
    for omit in 0..members.len() {
        let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
        for (i, name) in members.iter().enumerate() {
            if i != omit {
                z.start_file(*name, zip::write::SimpleFileOptions::default())?;
                z.write_all(&contents[i])?;
            }
        }
        let err = windows_executable(&z.finish()?.into_inner()).unwrap_err();
        assert!(err.to_string().contains("archive layout"));
    }
    Ok(())
}

#[test]
fn archive_links() -> Result<()> {
    let f = Fixture::new()?;
    let mut data = f.files[&WINDOWS.filename(&f.dist.version)].clone();
    let cd = zip::ZipArchive::new(Cursor::new(&data))?.central_directory_start() as usize;
    data[cd + 38..cd + 42].copy_from_slice(&(0o120777u32 << 16).to_le_bytes());
    assert!(windows_executable(&data).is_err());
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
        vec![],
        flate2::Compression::default(),
    ));
    let mut h = tar::Header::new_ustar();
    h.set_entry_type(tar::EntryType::Symlink);
    h.set_size(0);
    tar.append_link(&mut h, LINUX.exe, "target")?;
    let bytes = tar.into_inner()?.finish()?;
    assert!(
        archive::unpack(LINUX, &bytes)
            .unwrap_err()
            .to_string()
            .contains("tar metadata")
    );
    Ok(())
}
