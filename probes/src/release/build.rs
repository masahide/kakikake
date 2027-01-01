use super::{Build, Source, TARGETS, check_version, digest, root, write_new};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::PathBuf,
    process::Command,
};

pub(super) fn output(tool: &str, args: &[&str]) -> Result<String> {
    let result = Command::new(tool)
        .args(args)
        .current_dir(root())
        .output()
        .with_context(|| format!("start {tool}"))?;
    ensure!(
        result.status.success(),
        "{tool} {args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(String::from_utf8(result.stdout)?.trim().to_owned())
}

pub(super) fn source_info() -> Result<Source> {
    let version = env::var("KAKIKAKE_RELEASE").context("set KAKIKAKE_RELEASE")?;
    check_version(&version)?;
    let rust = output("rustc", &["-vV"])?;
    let field = |name: &str| -> Result<String> {
        Ok(rust
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .context("rustc version")?
            .into())
    };
    Ok(Source {
        version,
        commit: output("git", &["rev-parse", "HEAD"])?,
        rustc: field("commit-hash: ")?,
        rust: field("release: ")?,
        lock: digest(fs::read_to_string(root().join("Cargo.lock"))?.replace("\r\n", "\n")),
    })
}

pub(super) fn dependencies(target: &str) -> Result<BTreeMap<String, char>> {
    let tree = |edges: &str| -> Result<BTreeSet<String>> {
        let lines = output(
            "cargo",
            &[
                "tree",
                "--frozen",
                "--target",
                target,
                "--edges",
                edges,
                "--prefix",
                "none",
                "--format",
                "{p}",
                "--charset",
                "ascii",
            ],
        )?;
        let re = regex::Regex::new(r"(?m)^(\S+) v(\S+)")?;
        Ok(re
            .captures_iter(&lines)
            .filter(|c| &c[1] != "kakikake")
            .map(|c| format!("{}-{}", &c[1], &c[2]))
            .collect())
    };
    let full = tree("normal,build")?;
    let normal = tree("normal,no-proc-macro")?;
    ensure!(
        !normal.is_empty() && normal.is_subset(&full),
        "inconsistent Cargo dependency graph"
    );
    Ok(full
        .into_iter()
        .map(|key| {
            let role = if normal.contains(&key) { 'N' } else { 'B' };
            (key, role)
        })
        .collect())
}

#[cfg(windows)]
fn short_path(path: &std::path::Path) -> Result<PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let wide = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let mut buf = vec![0_u16; 32768];
    // Both buffers are valid UTF-16 storage for the duration of the call.
    let n = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetShortPathNameW(
            wide.as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as u32,
        )
    } as usize;
    ensure!(n > 0 && n < buf.len(), "short path unavailable");
    Ok(std::ffi::OsString::from_wide(&buf[..n]).into())
}

fn environment(command: &mut Command, target: &str) -> Result<()> {
    let home = env::home_dir().context("home directory")?;
    let mut roots = vec![root().to_owned(), home];
    roots.extend(
        ["CARGO_HOME", "RUSTUP_HOME"]
            .into_iter()
            .filter_map(env::var_os)
            .map(PathBuf::from),
    );
    command
        .env_remove("RUSTFLAGS")
        .env("CARGO_TARGET_DIR", root().join("target"));
    #[cfg(windows)]
    {
        ensure!(
            target == super::WINDOWS.triple,
            "native Windows builds only"
        );
        roots.swap(0, 1);
        let mut flags = vec![
            String::from("-Clink-arg=/PDBALTPATH:%_PDB%"),
            String::from("-Ctarget-feature=+crt-static"),
        ];
        let mut cflags = vec!["/experimental:deterministic".to_owned()];
        for (index, path) in roots.iter().enumerate() {
            let full = path.canonicalize()?;
            let raw = full.to_str().context("build path")?;
            let full = PathBuf::from(raw.strip_prefix(r"\\?\").unwrap_or(raw));
            for p in BTreeSet::from([short_path(&full)?, full]) {
                let p = p.to_str().context("build path")?;
                let dest = format!(r"C:\build\source{index}");
                flags.push(format!("--remap-path-prefix={p}={dest}"));
                flags.push(format!(
                    "--remap-path-prefix={}={dest}",
                    p.replace('\\', "/")
                ));
                cflags.push(format!(r#""/pathmap:{p}={dest}""#));
            }
        }
        let tmp = root().join("target/tmp");
        fs::create_dir_all(&tmp)?;
        command
            .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
            .env("CL", cflags.join(" "))
            .env("CARGO_NET_OFFLINE", "true")
            .env("TMP", &tmp)
            .env("TEMP", tmp);
    }
    #[cfg(unix)]
    {
        let maps: Vec<_> = roots
            .iter()
            .enumerate()
            .map(|(i, p)| format!("{}=/build/{i}", p.display()))
            .collect();
        command.env(
            "CARGO_ENCODED_RUSTFLAGS",
            maps.iter()
                .map(|m| format!("--remap-path-prefix={m}"))
                .collect::<Vec<_>>()
                .join("\x1f"),
        );
        command.env(
            "CFLAGS",
            maps.iter()
                .map(|m| format!("-ffile-prefix-map={m}"))
                .collect::<Vec<_>>()
                .join(" "),
        );
        if target == super::MACOS.triple {
            command
                .env("MACOSX_DEPLOYMENT_TARGET", "11.0")
                .env("TMPDIR", env::temp_dir().canonicalize()?);
        }
    }
    Ok(())
}

#[cfg(windows)]
fn check_paths(bytes: &[u8]) -> Result<()> {
    let home = env::home_dir().context("home directory")?;
    let short = short_path(&home)?;
    let data = bytes.to_ascii_lowercase();
    for marker in [
        home.as_os_str(),
        home.file_name().context("home name")?,
        short.as_os_str(),
        short.file_name().context("short home name")?,
        std::ffi::OsStr::new(r"\Users\"),
        std::ffi::OsStr::new("/Users/"),
    ] {
        let s = marker.to_str().context("home path")?;
        if s.chars().count() < 4 {
            continue;
        }
        for m in [
            s.as_bytes().to_vec(),
            s.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        ] {
            let m = m.to_ascii_lowercase();
            ensure!(
                !data.windows(m.len()).any(|v| v == m),
                "possible local name in output"
            );
        }
    }
    Ok(())
}

#[cfg(unix)]
fn check_paths(bytes: &[u8]) -> Result<()> {
    for marker in [b"/Users/".as_slice(), b"/home/"] {
        ensure!(
            !bytes.windows(marker.len()).any(|s| s == marker),
            "local build path"
        );
    }
    Ok(())
}

pub fn build(triple: &str) -> Result<()> {
    let target = TARGETS
        .into_iter()
        .find(|t| t.triple == triple)
        .context("unsupported release target")?;
    let source = source_info()?;
    ensure!(
        output("rustc", &["-vV"])?
            .lines()
            .any(|line| line == format!("host: {triple}")),
        "native builds only"
    );
    let stage = root().join("target/release-input");
    fs::create_dir_all(stage.parent().unwrap())?;
    ensure!(!stage.try_exists()?, "release-input already exists");
    let cargo = || {
        let mut cmd = Command::new("cargo");
        cmd.current_dir(root());
        cmd
    };
    ensure!(
        cargo()
            .args(["fetch", "--locked", "--target", triple])
            .status()?
            .success(),
        "cargo fetch"
    );
    let binary = root()
        .join("target")
        .join(triple)
        .join("release")
        .join(target.exe);
    // Exercise a real version change without any dependency on older releases.
    // The trial binary stays in the private build input, never in the release.
    let mut trial = cargo();
    environment(&mut trial, triple)?;
    ensure!(
        trial
            .env("KAKIKAKE_RELEASE", "v0.0.0-0")
            .args(["build", "--release", "--frozen", "--target", triple])
            .status()?
            .success(),
        "build upgrade fixture"
    );
    let baseline = fs::read(&binary)?;
    for action in ["build", "test"] {
        let mut cmd = cargo();
        environment(&mut cmd, triple)?;
        ensure!(
            cmd.args([action, "--release", "--frozen", "--target", triple])
                .status()?
                .success(),
            "cargo {action}"
        );
    }
    let version = Command::new(&binary).arg("--version").output()?;
    ensure!(
        version.status.success()
            && String::from_utf8(version.stdout)?.trim() == format!("kakikake {}", source.version),
        "wrong embedded version"
    );
    ensure!(
        Command::new(&binary)
            .arg("--help")
            .current_dir(root())
            .status()?
            .success(),
        "CLI help"
    );
    let data = fs::read(binary)?;
    ensure!(
        data != baseline,
        "upgrade fixture must differ from the release"
    );
    target.check_binary(&data)?;
    check_paths(&data)?;
    let record = Build {
        source,
        target: triple.into(),
        sha256: digest(&data),
        dependencies: dependencies(triple)?,
    };
    fs::create_dir(&stage)?;
    write_new(&stage.join(format!("trial-{}", target.exe)), &baseline)?;
    write_new(&stage.join(target.exe), &data)?;
    write_new(&stage.join("build.json"), &serde_json::to_vec(&record)?)?;
    println!("{}  {}", record.sha256, target.exe);
    Ok(())
}
