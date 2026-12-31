mod emulator;
use crate::cli::{Cli, executable, items, p, reference, string, temp};
use anyhow::{Result, ensure};
use emulator::{Bucket, Controlled, Emulator, Fault};
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
};

const PREFIX: &str = "cli/同期/";
const NOTE: &str = "資料/計画.md";
const HEAD: &str = "cli/同期/head";

#[derive(clap::Args)]
pub struct Options {
    executable: PathBuf,
    /// Path to the standalone fake-gcs-server binary.
    #[arg(long)]
    server: PathBuf,
}

pub fn run(options: Options, recover: bool) -> Result<()> {
    let exe = executable(&options.executable)?;
    let dir = temp("kk-gcs-")?;
    let emulator = Emulator::start(&executable(&options.server)?, dir.path())?;
    let store = &emulator.bucket;
    let mut test = Test {
        exe: &exe,
        base: dir.path(),
        store,
        address: &store.address,
    };
    if recover {
        let proxy = Controlled::new(store)?;
        test.address = &proxy.listener.address;
        let result = test.recovery(&proxy);
        proxy.listener.check()?;
        result?;
        proxy.check()?;
    } else {
        test.sync()?;
    }
    drop(emulator);
    dir.close()?;
    Ok(())
}

struct Test<'a> {
    exe: &'a Path,
    base: &'a Path,
    store: &'a Bucket,
    address: &'a str,
}
impl Test<'_> {
    fn device(&self, name: &str) -> Cli {
        let mut pc = Cli::new(self.exe, self.base, name);
        pc.git = false;
        pc.root = self.base.join(format!("ノート {name}"));
        pc.home = self.base.join(format!("台帳 {name}"));
        pc
    }
    fn uri(&self) -> String {
        format!("gs://{}/{}", self.store.name, PREFIX.trim_end_matches('/'))
    }
    fn register(&self, op: &str, name: &str, extra: &[&str]) -> Result<Cli> {
        let pc = self.device(name);
        pc.run(
            &[
                &[
                    "vault",
                    op,
                    p(&pc.root),
                    "--device",
                    name,
                    "--gcs",
                    &self.uri(),
                    "--gcs-emulator",
                    self.address,
                    "--key-file",
                    p(&self.base.join("recovery.kr")),
                ][..],
                extra,
            ]
            .concat(),
        )?;
        Ok(pc)
    }

    fn sync(&self) -> Result<()> {
        let a = self.register("init", "自宅", &[])?;
        let first = a.add("--new", NOTE, "SYNTHETIC_A 最初の一行")?;
        ensure!(a.sync()?["sent"] == 1, "initial publish");
        let b = self.register("join", "外出先", &[])?;
        ensure!(b.read(NOTE)? == a.read(NOTE)?, "join");
        let second = b.add("--to", &first, "SYNTHETIC_B 追記")?;
        ensure!(
            b.sync()?["sent"] == 1 && a.sync()?["applied"] == 1,
            "round trip"
        );
        b.sync()?;
        ensure!(
            b.run(&["status", &second])?["peers"][0]["state"] == "received",
            "receipt"
        );
        ensure!(b.read(NOTE)? == a.read(NOTE)?, "append");
        let c = self.register("join", "追加", &["--exclude", "資料"])?;
        ensure!(!c.root.join(NOTE).exists(), "excluded work file");
        ensure!(
            c.expect(&["show", &second], 3)?["error"]["code"] == "not_downloaded",
            "exclusion"
        );
        a.sync()?;
        b.sync()?;
        let left = a.add("--to", &second, "SYNTHETIC_left")?;
        let right = b.add("--to", &second, "SYNTHETIC_right")?;
        let (ar, br) = thread::scope(|s| {
            let handle = s.spawn(|| a.sync());
            let other = b.sync();
            (handle.join().unwrap(), other)
        });
        ensure!(
            ar?["sent"] == 1 && br?["sent"] == 1,
            "two conditional publications"
        );
        for (pc, branch) in [(&a, &left), (&b, &right)] {
            ensure!(pc.sync()?["conflicts"] == 1, "one conflict");
            ensure!(
                pc.run(&["show", branch])?["items"][0]["text"]
                    == String::from_utf8(pc.read(NOTE)?)?,
                "preserve original"
            );
        }
        let status = a.run(&["status"])?;
        let id = string(&status["conflicts"][0]["conflict_id"])?;
        let resolved = reference(&a.confirm(&["sync", "resolve", id, "--use", &right], 0)?)?;
        a.sync()?;
        b.sync()?;
        a.sync()?;
        ensure!(
            string(&b.run(&["show", &resolved])?["items"][0]["text"])?.ends_with("SYNTHETIC_right"),
            "resolved"
        );
        let old = self.store.list()?;
        ensure!(
            old.len() == 6,
            "five bodies, one catalog and no orphan reservations"
        );
        fs::write(a.root.join(NOTE), b"TEST_WITHHOLD_SYNTHETIC")?;
        ensure!(
            a.sync()?["sent"] == 0 && self.store.list()? == old,
            "withheld save"
        );
        for (name, generation) in old {
            let (version, data) = self.store.read(&name)?;
            ensure!(
                version == generation && data.starts_with(b"KKG1"),
                "versioned object"
            );
            for marker in ["SYNTHETIC", "TEST_WITHHOLD", "計画.md", "外出先"] {
                ensure!(
                    !name.contains(marker)
                        && !data.windows(marker.len()).any(|s| s == marker.as_bytes()),
                    "cleartext"
                );
            }
        }
        let previous = self.store.read(HEAD)?.0;
        let pending = b.add("--to", &resolved, "SYNTHETIC_pending")?;
        let changed = self.store.put(HEAD, b"invalid", previous)?;
        ensure!(
            b.expect(&["sync"], 4)?["error"]["code"] == "verification_failed",
            "malformed head"
        );
        ensure!(
            self.store.read(HEAD)?.0 == changed,
            "no overwrite after failure"
        );
        ensure!(
            string(&b.run(&["show", &pending])?["items"][0]["text"])?
                .ends_with("SYNTHETIC_pending"),
            "offline"
        );
        println!(
            "GCS sync, receipts, exclusions, conflicts, encrypted objects, withheld content and malformed catalog OK"
        );
        Ok(())
    }

    fn restore(&self, name: &str, content: Option<&[u8]>, pruned: bool) -> Result<()> {
        let fresh = self.device(name);
        let out = self.base.join(format!("復元 {name}"));
        let key = self.base.join("recovery.kr");
        let uri = self.uri();
        let mut args = vec![
            "restore",
            "--from",
            "cloud",
            "--to",
            p(&out),
            "--key-file",
            p(&key),
            "--gcs",
            &uri,
            "--gcs-emulator",
            "127.0.0.1:0",
        ];
        let before = self.store.list()?;
        let bad = fresh.call(&args, &[], 2, true)?;
        ensure!(
            bad["error"]["code"] == "invalid_argument" && !out.exists(),
            "invalid emulator"
        );
        args.pop();
        args.extend([self.address, "--history"]);
        let doc = fresh.call(&args, &[], if pruned { 8 } else { 0 }, true)?;
        ensure!(
            doc["sync_started"] == false && self.store.list()? == before,
            "restore wrote to cloud"
        );
        ensure!(
            !fresh.root.exists()
                && crate::files::names(&fresh.home.join("vaults-v1"))?
                    .iter()
                    .all(|n| n.len() != 64),
            "restore registered a device"
        );
        if let Some(bytes) = content {
            ensure!(fs::read(out.join(NOTE))? == bytes, "standalone restore");
            if pruned {
                ensure!(
                    doc["omissions"]["history_pruned"] == 1 && doc["complete"] == false,
                    "pruned gap"
                );
            } else {
                ensure!(
                    items(&doc)?.len() == 2 && doc["complete"] == true,
                    "two stored versions"
                );
            }
        } else {
            ensure!(
                items(&doc)?.is_empty() && !out.join(NOTE).exists(),
                "stopped data is absent"
            );
        }
        Ok(())
    }

    fn recovery(&self, proxy: &Controlled) -> Result<()> {
        let a = self.register("init", "甲", &[])?;
        let before = self.store.list()?;
        let first = a.add("--new", NOTE, "SYNTHETIC_first")?;
        proxy.arm(Fault::Full)?;
        ensure!(
            a.expect(&["sync"], 7)?["error"]["code"] == "quota_exceeded",
            "507"
        );
        let status = a.run(&["status"])?;
        proxy.check()?;
        ensure!(
            status["sync_stop"]["reason"] == "cloud_full"
                && status["next_steps"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty()),
            "quota diagnosis"
        );
        ensure!(
            self.store.list()? == before && a.read(NOTE)? == b"SYNTHETIC_first",
            "full store must leave original local"
        );
        ensure!(
            a.sync()?["sent"] == 1 && a.run(&["status"])?["sync_stop"].is_null(),
            "quota recovery"
        );
        let b = self.register("join", "乙", &[])?;
        a.sync()?;
        let second = a.add("--to", &first, "SYNTHETIC_second")?;
        proxy.arm(Fault::AfterPublish)?;
        ensure!(
            a.expect(&["sync"], 7)?["error"]["code"] == "sync_unavailable",
            "503 after publish"
        );
        proxy.check()?;
        let since = self.store.list()?;
        ensure!(since.len() == 3, "one publication at backend");
        ensure!(
            a.sync()?["sent"] == 0 && self.store.list()? == since,
            "no duplicate publication"
        );
        ensure!(b.sync()?["received"] == 1, "one downloaded version");
        a.sync()?;
        let content = b"SYNTHETIC_first\nSYNTHETIC_second";
        ensure!(b.read(NOTE)? == content, "recovered content");
        self.restore("未登録1", Some(content), false)?;
        let mut prior = self.store.list()?;
        prior.retain(|(n, _)| n != HEAD);
        proxy.arm(Fault::AfterPublish)?;
        ensure!(
            a.confirm(&["vault", "prune", "--shared", "--text-days", "0"], 7)?["error"]["code"]
                == "sync_unavailable",
            "prune response lost"
        );
        proxy.check()?;
        a.sync()?;
        b.sync()?;
        let c = self.register("join", "丙", &[])?;
        for pc in [&a, &b, &c] {
            ensure!(
                pc.expect(&["show", &first], 3)?["error"]["code"] == "history_pruned",
                "pruned"
            );
            ensure!(pc.read(NOTE)? == content, "kept version");
            let status = pc.run(&["status"])?;
            let storage = &status["storage"]["cloud"];
            ensure!(
                storage["reclaimable_bytes"].is_null()
                    && storage["reason"] == "gcs_retention_unverified",
                "unknown physical reclamation"
            );
        }
        ensure!(
            prior.is_subset(&self.store.list()?),
            "older bodies retained"
        );
        self.restore("未登録2", Some(content), true)?;
        a.sync()?;
        b.add("--to", &second, "SYNTHETIC_offline")?;
        proxy.arm(Fault::AfterPublish)?;
        let stop = a.confirm(&["vault", "purge", "--file", &second], 7)?;
        proxy.check()?;
        ensure!(
            stop["error"]["code"] == "sync_unavailable",
            "purge response lost"
        );
        let reason = |v: &serde_json::Value, s: &str| {
            v["erasure"]["reasons"]
                .as_array()
                .is_some_and(|r| r.iter().any(|v| v == s))
        };
        ensure!(
            reason(&a.run(&["status"])?, "stop_unconfirmed"),
            "unconfirmed stop"
        );
        a.sync()?;
        ensure!(b.sync()?["sent"] == 0, "no republication");
        let status = b.run(&["status"])?;
        ensure!(status["erasure"]["erased"] == false, "erasure");
        for item in [
            "device_erasure_unverified",
            "gcs_objects_unverified",
            "gcs_generations_unverified",
            "gcs_retention_unverified",
            "quarantine_pending",
        ] {
            ensure!(reason(&status, item), "missing erasure limit: {item}");
        }
        let id = string(&status["quarantines"][0]["quarantine_id"])?;
        let new = self.base.join("救出");
        let result = b.confirm(&["sync", "resolve", id, "--rescue", p(&new)], 0)?;
        ensure!(
            fs::read(new.join(string(&result["items"][0]["output"])?))?
                == [&content[..], b"\nSYNTHETIC_offline"].concat(),
            "saved offline edit"
        );
        ensure!(
            b.confirm(&["sync", "resolve", id, "--release", p(&new)], 0)?["resolved"] == true,
            "release"
        );
        ensure!(
            !reason(&b.run(&["status"])?, "quarantine_pending"),
            "released on one device"
        );
        ensure!(
            prior.is_subset(&self.store.list()?),
            "purge did not erase old objects"
        );
        self.restore("未登録3", None, false)?;
        println!(
            "GCS quota, lost replies, retained objects, offline rescue and read-only restore OK"
        );
        Ok(())
    }
}
