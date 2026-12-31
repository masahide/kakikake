use super::{
    Trial,
    corpus::binary,
    store::{HEAD, Store},
};
use crate::{
    cli::{self, items, p, reference},
    http::Reply,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags};
use std::{
    collections::BTreeSet,
    fs,
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
    time::Duration,
};

const PRUNE: &[&str] = &["vault", "prune", "--shared", "--text-days", "0"];
const LIMIT: Duration = Duration::from_secs(30);

fn fail(store: &Store, op: &'static str, after: bool, status: u16) -> Result<()> {
    store.hook(op, after, 1, move |_, _| Ok(Some(Reply::status(status))))
}

fn damage(store: &Store) -> Result<()> {
    store.hook("GET_body", false, 1, |s, name| {
        let (generation, mut body) = s.read(name)?;
        *body.last_mut().context("empty body")? ^= 1;
        Ok(Some(Reply::object(generation, body)))
    })
}

pub(super) fn failures(t: &Trial) -> Result<()> {
    let s = &t.store;
    let (a, b) = (t.pc("A"), t.pc("B"));
    t.register("A", "init", &[])?;
    t.register("B", "join", &[])?;
    a.sync()?;
    let base = s.read(HEAD)?;
    let x = a.add("--new", "x.md", "original")?;
    let y = a.add("--new", "y.md", "separate")?;
    fail(s, "POST_body", false, 507)?;
    ensure!(
        a.expect(&["sync"], 7)?["error"]["code"] == "quota_exceeded",
        "quota"
    );
    ensure!(
        s.read(HEAD)? == base && s.snapshot().values().any(|v| v.1 == 0),
        "reservation"
    );

    // Stop only the child started by this test, after body commit and before its reply.
    let (written, wait) = mpsc::channel();
    let (resume, blocked) = mpsc::channel();
    let blocked = Mutex::new(blocked);
    s.hook("POST_body", true, 1, move |_, _| {
        written.send(())?;
        blocked.lock().unwrap().recv_timeout(LIMIT)?;
        Ok(Some(Reply::disconnect()))
    })?;
    let mut child = cli::spawn(&mut a.command(&["sync"], false), false)?;
    let event = wait.recv_timeout(LIMIT);
    let stop = cli::terminate(&mut child);
    let _ = resume.send(());
    stop?;
    event.context("waiting for body commit")?;
    ensure!(
        s.read(HEAD)? == base && s.snapshot().values().all(|v| v.1 > 0),
        "committed body only"
    );
    for id in [x, y] {
        ensure!(
            a.run(&["status", &id])?["cloud"]["state"] == "unconfirmed",
            "publication status"
        );
    }
    s.clear();
    fail(s, "POST_head", true, 503)?;
    ensure!(
        a.expect(&["sync"], 7)?["error"]["code"] == "sync_unavailable",
        "lost reply"
    );
    let generation = s.read(HEAD)?;
    ensure!(
        s.count("POST_body") == 0 && generation != base,
        "reused body"
    );
    ensure!(
        a.sync()?["sent"] == 0 && s.read(HEAD)? == generation,
        "no duplicate publication"
    );
    let local = b.add("--new", "pending.md", "pending")?;
    damage(s)?;
    ensure!(
        b.expect(&["sync"], 4)?["error"]["code"] == "verification_failed",
        "damaged body"
    );
    ensure!(
        !b.root.join("x.md").exists()
            && !b.root.join("y.md").exists()
            && s.read(HEAD)? == generation,
        "no partial apply"
    );
    ensure!(
        b.run(&["show", &local])?["items"][0]["text"] == "pending",
        "keep pending"
    );
    s.clear();
    let result = b.sync()?;
    ensure!(
        result["received"] == 2 && result["sent"] == 1 && s.count("GET_body") == 2,
        "retry and readback"
    );
    a.sync()?;
    let visible = a.add("--new", "a.md", "visible")?;
    let excluded = a.add("--new", "b.md", "excluded")?;
    let prior = s.snapshot();
    s.hook("POST_body", true, 1, |_, _| Ok(Some(Reply::disconnect())))?;
    ensure!(
        a.expect(&["sync"], 7)?["error"]["code"] == "sync_unavailable",
        "lost body reply"
    );
    let orphans: Vec<_> = s
        .snapshot()
        .into_keys()
        .filter(|k| !prior.contains_key(k))
        .collect();
    ensure!(orphans.len() == 1, "one orphan");
    a.confirm(&["vault", "scope", "--exclude", "b.md"], 0)?;
    ensure!(a.sync()?["sent"] == 1, "scope change");
    ensure!(
        !s.snapshot().contains_key(&orphans[0]) && s.count("DELETE_body") == 1,
        "remove orphan"
    );
    ensure!(
        b.sync()?["received"] == 1 && b.run(&["show", &visible])?["items"][0]["text"] == "visible",
        "only visible version"
    );
    ensure!(
        b.expect(&["show", &excluded], 3)?["error"]["code"] == "ref_not_found",
        "excluded version"
    );
    println!("Quota, forced exit, lost replies, corruption, scope change and reclamation OK");
    Ok(())
}

pub(super) fn single_retry(t: &Trial) -> Result<()> {
    let s = &t.store;
    let (a, c) = (t.pc("A"), t.pc("C"));
    t.register("A", "init", &[])?;
    let old = a.add("--new", "memo.md", "original")?;
    let current = a.add("--to", &old, "updated")?;
    ensure!(a.sync()?["sent"] == 2, "initial versions");
    t.register("B", "join", &[])?;
    a.sync()?;
    fail(s, "POST_head", false, 503)?;
    a.confirm(PRUNE, 7)?;
    s.clear();
    ensure!(
        a.confirm(PRUNE, 0)?["pruned"] == 1 && s.count("POST_body") == 0,
        "reuse single pack"
    );
    s.clear();
    t.register("C", "join", &[])?;
    let expected = "original\nupdated";
    ensure!(s.sizes() == [expected.len() + 32], "raw pack size");
    ensure!(
        c.run(&["show", &current])?["items"][0]["text"] == expected,
        "kept text"
    );
    ensure!(
        c.expect(&["show", &old], 3)?["error"]["code"] == "history_pruned",
        "pruned"
    );
    println!("Single-member rewrite retry OK");
    Ok(())
}

pub(super) fn recheck(t: &Trial) -> Result<()> {
    let s = &t.store;
    let (a, b) = (t.pc("A"), t.pc("B"));
    t.register("A", "init", &[])?;
    let x = a.add("--new", "x.md", "original")?;
    let y = a.add("--new", "y.md", "other")?;
    a.confirm(&["replacement", "hold", "--path", "x.md"], 0)?;
    let pc = a.clone();
    s.hook("GET_body", false, 1, move |s, name| {
        let tmp = pc.base.join("replacement");
        fs::write(&tmp, b"different")?;
        fs::rename(tmp, pc.root.join("x.md"))?;
        ensure!(pc.run(&["scan"])?["held"] == 1, "held");
        let (generation, data) = s.read(name)?;
        Ok(Some(Reply::object(generation, data)))
    })?;
    s.clear();
    let report = a.sync()?;
    ensure!(
        report["sent"] == 1 && report["unsent"]["identity_unknown"] == 1,
        "eligibility"
    );
    ensure!(
        s.count("POST_body") == 2
            && s.count("DELETE_body") == 1
            && s.count("POST_head") == 1
            && s.snapshot().len() == 2,
        "replan"
    );
    t.register("B", "join", &[])?;
    ensure!(
        !b.root.join("x.md").exists() && a.read("x.md")? == b"different",
        "changed working file"
    );
    ensure!(
        b.expect(&["show", &x], 3)?["error"]["code"] == "ref_not_found"
            && b.run(&["show", &y])?["items"][0]["text"] == "other",
        "scope"
    );
    println!("Eligibility during readback, replanning and stale pack reclamation OK");
    Ok(())
}

pub(super) fn maintenance(t: &Trial) -> Result<()> {
    let s = &t.store;
    let (a, b, c, d) = (t.pc("A"), t.pc("B"), t.pc("C"), t.pc("D"));
    t.register("A", "init", &[])?;
    let keep = a.add("--new", "keep.md", "keep")?;
    let old = a.add("--new", "x.md", "original")?;
    let current = a.add("--to", &old, "new")?;
    let stop = a.add("--new", "stop.md", "stop")?;
    ensure!(a.sync()?["sent"] == 4, "initial versions");
    s.clear();
    let restore = |out: &std::path::Path, history: bool, code: i32| {
        let key = t.base.join("recovery.kr");
        let mut args = vec![
            "restore",
            "--from",
            "cloud",
            "--to",
            p(out),
            "--key-file",
            p(&key),
        ];
        args.extend(t.backend());
        if history {
            args.push("--history");
        }
        d.call(&args, &[], code, true)
    };
    let out = t.base.join("current-only");
    let selected = restore(&out, false, 0)?;
    ensure!(s.sizes().len() == 1, "current-only pack reads");
    let ids = items(&selected)?
        .iter()
        .map(reference)
        .collect::<Result<BTreeSet<_>>>()?;
    ensure!(
        ids == BTreeSet::from([keep.clone(), current.clone(), stop.clone()]),
        "current-only refs"
    );
    ensure!(
        fs::read(out.join("x.md"))? == b"original\nnew"
            && !out.join(".history").join(&old).exists(),
        "current-only result"
    );
    t.register("B", "join", &[])?;
    a.sync()?;
    b.add("--to", &stop, "offline")?;
    let before = s.read(HEAD)?;
    damage(s)?;
    ensure!(
        a.confirm(PRUNE, 4)?["error"]["code"] == "verification_failed",
        "damaged prune"
    );
    ensure!(
        s.read(HEAD)? == before && s.snapshot().len() == 2,
        "damaged prune unchanged"
    );
    fail(s, "POST_head", false, 503)?;
    a.confirm(PRUNE, 7)?;
    ensure!(
        s.read(HEAD)? == before && a.run(&["show", &old])?["items"][0]["text"] == "original",
        "failed prune"
    );
    s.clear();
    fail(s, "POST_head", true, 503)?;
    a.confirm(PRUNE, 7)?;
    ensure!(s.count("POST_body") == 0, "no second rewrite");
    a.sync()?;
    a.expect(&["show", &old], 3)?;
    fail(s, "POST_head", true, 503)?;
    a.confirm(&["vault", "purge", "--file", &stop], 7)?;
    ensure!(a.sync()?["sent"] == 0 && b.sync()?["sent"] == 0, "stop");
    ensure!(
        b.read("stop.md")? == b"stop\noffline"
            && b.run(&["status"])?["quarantines"]
                .as_array()
                .is_some_and(|v| !v.is_empty()),
        "quarantine"
    );
    s.clear();
    t.register("C", "join", &["--exclude", "keep.md"])?;
    ensure!(
        s.sizes().len() == 1
            && !c.root.join("stop.md").exists()
            && !c.root.join("keep.md").exists(),
        "excluded files"
    );
    let vaults = c.home.join("vaults-v1");
    let paths: Vec<_> = crate::files::names(&vaults)?
        .iter()
        .map(|n| vaults.join(n).join("ledger.db"))
        .filter(|p| p.is_file())
        .collect();
    ensure!(paths.len() == 1, "one ledger");
    {
        let db = Connection::open_with_flags(&paths[0], OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let ids = db
            .prepare("SELECT id FROM body")?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ensure!(ids == [current.clone()], "only selected body in ledger");
    }
    for (id, code) in [
        (&keep, "not_downloaded"),
        (&old, "history_pruned"),
        (&stop, "ref_not_found"),
    ] {
        ensure!(
            c.expect(&["show", id], 3)?["error"]["code"] == code,
            "{code}"
        );
    }
    let excluded = t.base.join("excluded.md");
    ensure!(
        c.expect(&["restore", &keep, "--to", p(&excluded)], 3)?["error"]["code"]
            == "not_downloaded"
            && !excluded.exists(),
        "excluded restore"
    );
    ensure!(
        c.run(&["show", &current])?["items"][0]["text"] == "original\nnew",
        "new text"
    );
    let state = s.read(HEAD)?;
    let incomplete = t.base.join("incomplete");
    damage(s)?;
    restore(&incomplete, false, 4)?;
    ensure!(
        !incomplete.join("keep.md").exists() && !incomplete.join("x.md").exists(),
        "no damaged output"
    );
    s.clear();
    let out = t.base.join("detached");
    restore(&out, true, 8)?;
    ensure!(
        s.sizes().len() == 1 && s.read(HEAD)? == state,
        "read-only restore"
    );
    ensure!(
        !out.join("stop.md").exists()
            && fs::read(out.join("keep.md"))? == b"keep"
            && fs::read(out.join("x.md"))? == b"original\nnew",
        "detached files"
    );
    println!(
        "Partial prune and stop, retained originals, excluded ledger and read-only restore OK"
    );
    Ok(())
}

pub(super) fn receiving_race(t: &Trial) -> Result<()> {
    let (a, b) = (t.pc("A"), t.pc("B"));
    t.register("A", "init", &[])?;
    t.register("B", "join", &[])?;
    for i in 0..257 {
        fs::write(a.root.join(format!("{i:03}.md")), i.to_string())?;
    }
    ensure!(a.sync()?["sent"] == 257, "initial publication");
    let reads = Arc::new(Mutex::new(BTreeSet::new()));
    let seen = reads.clone();
    t.store.hook("GET_body", false, 2, move |_, name| {
        let mut set = seen.lock().unwrap();
        ensure!(set.insert(name.to_owned()), "duplicate pack");
        if set.len() == 2 {
            fs::write(a.root.join("new.md"), b"late")?;
            ensure!(a.sync()?["sent"] == 1, "late update");
        }
        Ok(None)
    })?;
    let doc = b.sync()?;
    ensure!(
        reads.lock().unwrap().len() == 2 && doc["received"] == 258 && doc["applied"] == 258,
        "catalog refresh"
    );
    ensure!(
        b.sync()?["received"] == 0 && t.history("A", 258)? == t.history("B", 258)?,
        "no double count"
    );
    println!("Mid-download catalog change preserves the first batch and logical counts OK");
    Ok(())
}

pub(super) fn competing(t: &Trial) -> Result<()> {
    let (a, b) = (t.pc("A"), t.pc("B"));
    t.register("A", "init", &[])?;
    let x = a.add("--new", "x.md", "x")?;
    let y = a.add("--new", "y.md", "y")?;
    a.sync()?;
    t.register("B", "join", &[])?;
    a.sync()?;
    for (pc, name) in [(&a, "A"), (&b, "B")] {
        for id in [&x, &y] {
            pc.add("--to", id, name)?;
        }
    }
    let barrier = (Mutex::new(0), Condvar::new());
    t.store.hook("POST_head", false, 2, move |_, _| {
        let mut count = barrier.0.lock().unwrap();
        *count += 1;
        barrier.1.notify_all();
        let (count, _) = barrier
            .1
            .wait_timeout_while(count, LIMIT, |c| *c < 2)
            .unwrap();
        ensure!(*count == 2, "second publication timed out");
        Ok(None)
    })?;
    t.store.clear();
    let (left, right) = thread::scope(|s| {
        let x = s.spawn(|| a.sync());
        let y = b.sync();
        (x.join().unwrap(), y)
    });
    ensure!(
        left?["sent"] == 2 && right?["sent"] == 2,
        "concurrent sends"
    );
    ensure!(
        t.store.count("POST_body") == 2 && t.store.snapshot().len() == 4,
        "published packs"
    );
    for (pc, name) in [(&a, "A"), (&b, "B")] {
        ensure!(
            pc.sync()?["conflicts"] == 2 && pc.read("x.md")? == format!("x\n{name}").as_bytes(),
            "conflict {name}"
        );
    }
    ensure!(
        t.history("A", 6)? == t.history("B", 6)?,
        "conflicting histories"
    );
    println!("Simultaneous conditional publication of two packs and conflict preservation OK");
    Ok(())
}

pub(super) fn expanded_git(t: &Trial) -> Result<()> {
    t.register("A", "init", &[])?;
    let (a, b) = (t.pc("A"), t.pc("B"));
    for i in 0..64 {
        fs::write(a.root.join(format!("{i:02}.png")), binary(i))?;
    }
    ensure!(a.sync()?["sent"] == 64, "binary upload");
    let sizes = t.snapshot()?;
    ensure!(
        sizes.len() == 9
            && sizes
                .iter()
                .filter(|(k, _)| *k != "head")
                .map(|(_, v)| v.1)
                .sum::<usize>()
                > 32 * 1024 * 1024,
        "expanded input size"
    );
    ensure!(
        t.register("B", "join", &[])?.0["recorded"] == 64,
        "binary join"
    );
    for i in 0..64 {
        ensure!(b.read(&format!("{i:02}.png"))? == binary(i), "binary {i}");
    }
    println!("Git batch split after compression expanded the input OK");
    Ok(())
}
