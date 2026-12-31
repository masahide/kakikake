use super::{
    Tree,
    output::{NOTICE, POINTS},
};
use anyhow::{Context, Result, ensure};
use regex::Regex;
use std::sync::LazyLock;

pub const REQUEST: &str = "recovery-q1";
pub const STAGES: [&str; 10] = [
    "prepared",
    "writing",
    "partial",
    "flushed",
    "db_in_progress",
    "done",
    "stage",
    "saved",
    "published",
    "created",
];

/// Match across rustfmt whitespace. Refuse to patch when the control flow changes.
fn edit(files: &mut Tree, module: &str, anchor: &str, before: &str, after: &str) -> Result<()> {
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\w+|[^\s\w]").unwrap());
    let key = format!("src/live/{module}.rs");
    let bytes = files.get_mut(&key).with_context(|| key.clone())?;
    let code = std::str::from_utf8(bytes)?;
    let pattern = TOKEN
        .find_iter(anchor)
        .map(|m| regex::escape(m.as_str()))
        .collect::<Vec<_>>()
        .join(r"\s*");
    let matcher = Regex::new(&pattern)?;
    let mut found = matcher.find_iter(code).filter(|m| {
        !code[..m.start()]
            .chars()
            .next_back()
            .is_some_and(|c| c == '_' || c.is_alphanumeric())
    });
    let matched = found
        .next()
        .with_context(|| format!("missing anchor: {module} {anchor}"))?;
    ensure!(
        found.next().is_none(),
        "ambiguous anchor: {module} {anchor}"
    );
    *bytes = format!(
        "{}{before}{}{after}{}",
        &code[..matched.start()],
        matched.as_str(),
        &code[matched.end()..]
    )
    .into_bytes();
    Ok(())
}

fn occurrences(files: &Tree, needle: &str) -> usize {
    files
        .values()
        .map(|v| String::from_utf8_lossy(v).matches(needle).count())
        .sum()
}

pub fn observer(files: &Tree) -> Result<Tree> {
    let mut copy = files.clone();
    edit(&mut copy, "sync", "mod transfer;", "pub(super) ", "")?;
    edit(
        &mut copy,
        "ledger",
        "v.check_root()?;",
        "",
        r#"
        if std::env::var_os("LAB_AUDIT").is_some() { recovery_audit(&v)?; }
    "#,
    )?;
    let audit = include_str!("audit.rs");
    ensure!(audit.contains(REQUEST), "audit request ID");
    copy.get_mut("src/live/ledger.rs")
        .context("ledger")?
        .extend_from_slice(audit.as_bytes());
    Ok(copy)
}

pub fn stop(files: &Tree) -> Result<Tree> {
    let mut copy = files.clone();
    copy.get_mut("src/live/mod.rs")
        .context("live module")?
        .extend_from_slice(include_bytes!("barrier.rs"));
    let mut patch = |module: &str, anchor: &str, before: &str, after: &str| {
        edit(&mut copy, module, anchor, before, after)
    };
    patch(
        "add",
        "self.prepare(w,Some(&data))?;",
        "",
        r#"
        if std::env::var_os("LAB_STOP").is_some() {
            std::fs::write("reserved", self.state.writes[&request].h.id.as_bytes()).unwrap();
            super::recovery_barrier("prepared");
        }
    "#,
    )?;
    patch(
        "writer",
        "let mut guard=fs::create(&self.root,&temp)?;",
        "",
        r#" super::recovery_barrier("stage");"#,
    )?;
    patch(
        "writer",
        "guard.publish_new(leaf)?;",
        r#"super::recovery_barrier("saved"); "#,
        r#" super::recovery_barrier("published");"#,
    )?;
    patch(
        "writer",
        "let before=guard.snapshot()?;",
        r#"if new_file {super::recovery_barrier("created");}"#,
        "",
    )?;
    patch(
        "writer",
        "self.set_step(req,Step::Writing)?;",
        "",
        r#" super::recovery_barrier("writing");"#,
    )?;
    patch(
        "fs/windows",
        "self.file.write_all(data)?;",
        r#"
        if std::env::var("LAB_STOP").as_deref() == Ok("partial") {
            assert!(data.len() >= 2);
            self.file.write_all(&data[..data.len()/2])?;
            super::super::recovery_barrier("partial");
        }
    "#,
        "",
    )?;
    patch(
        "writer",
        "self.finish(req,before.parent_id).map_err",
        r#"super::recovery_barrier("flushed");"#,
        "",
    )?;
    patch(
        "ledger",
        "tx.commit()?;",
        &format!(
            r#"
        if self.state.writes.get("{REQUEST}").is_some_and(|w| w.step == Step::Done) {{
            super::recovery_barrier("db_in_progress");
        }}
    "#
        ),
        "",
    )?;
    patch(
        "add",
        "self.receipt(&request,false,json)",
        r#"super::recovery_barrier("done");"#,
        "",
    )?;
    for stage in STAGES {
        ensure!(
            occurrences(&copy, &format!("recovery_barrier(\"{stage}\")")) == 1,
            "marker {stage}"
        );
    }
    Ok(copy)
}

pub fn exit_code(point: &str) -> i32 {
    81 + POINTS
        .iter()
        .position(|s| *s == point)
        .expect("declared stop point") as i32
}
fn halt(point: &str, extra: &str) -> String {
    format!(
        "\nif std::env::var(\"KK_OUTPUT_STOP\").as_deref() == Ok(\"{point}\") {{ {extra} std::process::exit({}); }}\n",
        exit_code(point)
    )
}

pub fn output(files: &Tree) -> Result<Tree> {
    let mut copy = files.clone();
    let mut patch = |module: &str, anchor: &str, before: &str, after: &str| {
        edit(&mut copy, module, anchor, before, after)
    };
    let stop = |point: &str| halt(point, "");
    let half = "assert!(data.len()>=2); self.file.write_all(&data[..data.len()/2])?;";
    patch(
        "fs/windows",
        "self.file.write_all(data)?;",
        &format!(
            "if self.path.ends_with(\"{NOTICE}\") {{{}}} else {{{}}}\n",
            halt("notice_half", half),
            halt("half", half)
        ),
        "",
    )?;
    patch(
        "destination",
        "crypto::create_private_dir(&stage)?;",
        "",
        &stop("directory"),
    )?;
    patch(
        "destination",
        "let mut marker = fs::create(stage, NOTICE)?;",
        "",
        &stop("notice_open"),
    )?;
    patch(
        "destination",
        "marker.write_checked(&[], explanation, false)?;",
        "",
        &stop("notice_written"),
    )?;
    patch(
        "fs/windows",
        "handle::rename_new(&dir, leaf)",
        &stop("renaming"),
        &format!("?;{}Ok(())", stop("renamed")),
    )?;
    patch(
        "destination",
        "fs::IncompleteNotice::checked(&self.path, NOTICE, &notice_id, explanation)?;",
        "",
        &stop("notice_checked"),
    )?;
    patch(
        "fs/windows",
        "let mut guard = acquire(root, rel, Mode::Output)?;",
        "",
        &stop("plain_open"),
    )?;
    patch(
        "fs/windows",
        "Ok(Self(guard)) } pub fn finish(self) -> io::Result<()> { keep_output(&self.0.file)",
        &stop("plain_checked"),
        "",
    )?;
    patch("destination", "write(&mut out)?;", "", &stop("all_checked"))?;
    patch("destination", "file.finish()?;", "", &stop("first_kept"))?;
    patch(
        "destination",
        "notice.finish()?;",
        &stop("all_kept"),
        &stop("done"),
    )?;
    patch(
        "destination",
        "fs::PendingOutput::new(self.parent()?, self.leaf()?, data)?.finish()?;",
        "",
        &stop("one_done"),
    )?;
    patch(
        "recovery/archive",
        "write_ciphertext(dir, INDEX, &index)?;",
        "",
        &stop("index"),
    )?;
    patch(
        "crypto/windows",
        "let result = operation(file.try_clone().map_err(|_| CryptoError::Io)?)?;",
        &stop("key_open"),
        &stop("key_checked"),
    )?;
    patch(
        "crypto",
        ".write_all(bytes).and_then(|_| file.sync_all())",
        "",
        &format!(".map(|_| {{{}}})", stop("key_written")),
    )?;
    patch(
        "crypto/windows",
        "super::super::fs::keep_output(&file).map_err(|_| CryptoError::Io)?;",
        "",
        &stop("key_kept"),
    )?;
    patch(
        "destination",
        "file.write_checked(&[], data, false)?;",
        "",
        &stop("first"),
    )?;
    patch(
        "destination",
        "fs::publish_directory(&stage, &identity, self.leaf()?)?;",
        &stop("ready"),
        &stop("published"),
    )?;
    patch(
        "crypto",
        "let result = file.write_all(bytes)",
        &halt(
            "key_half",
            "assert!(bytes.starts_with(RECOVERY)); file.write_all(&bytes[..bytes.len()/2]).map_err(|_|CryptoError::Io)?;",
        ),
        "",
    )?;
    patch(
        "recovery/archive",
        "key.export(&file.path, vault)?;",
        "",
        &stop("key_saved"),
    )?;
    patch(
        "ledger",
        r#"if tx.execute("DELETE FROM body WHERE id=?1", [id])? != 1 { return Err(Error::Corrupt); }"#,
        "",
        &stop("first_delete"),
    )?;
    patch(
        "ledger",
        "tx.commit()?;",
        &format!("if !remove.is_empty() {{{}}}\n", stop("before_commit")),
        &format!("\nif !remove.is_empty() {{{}}}\n", stop("committed")),
    )?;
    for point in POINTS {
        ensure!(
            occurrences(
                &copy,
                &format!("KK_OUTPUT_STOP\").as_deref() == Ok(\"{point}\")")
            ) == 1,
            "hook {point}"
        );
    }
    ensure!(
        occurrences(&copy, "KK_OUTPUT_STOP") == POINTS.len(),
        "unused stop site"
    );
    Ok(copy)
}
