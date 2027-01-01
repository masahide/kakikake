//! 模擬 op の呼び出しを数え、作成された Document は各試験のメモリ内だけに置く。
use super::support::{Fixture, Pc, mock_cli};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    thread::{self, JoinHandle},
    time::Duration,
};
use tempfile::TempDir;
use zeroize::Zeroizing;

const ACCOUNT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
const VAULT: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbb";
const UNKNOWN: &str = "zzzzzzzzzzzzzzzzzzzzzzzzzz";

fn path(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[derive(Default)]
struct Store {
    docs: BTreeMap<String, Zeroizing<Vec<u8>>>,
    note: Option<String>,
    reject_edit: bool,
    calls: Vec<&'static str>,
    reject_create: bool,
    rejected: Option<Zeroizing<Vec<u8>>>,
    lose_reply: bool,
    create_response: Option<fn(&str) -> Value>,
    mismatch: bool,
}

impl Store {
    fn reply(&mut self, request: &[u8], socket: &mut TcpStream) {
        // create は既存の .recovery と同じ 100 バイト、get は ID のみ。
        if request.len() == 100 && request.starts_with(b"KKR1") {
            self.calls.push("create");
            if self.reject_create {
                self.rejected = Some(Zeroizing::new(request.to_vec()));
                return;
            }
            let id = char::from(b'd' + self.docs.len() as u8)
                .to_string()
                .repeat(26);
            self.docs
                .insert(id.clone(), Zeroizing::new(request.to_vec()));
            if !self.lose_reply {
                let response = self
                    .create_response
                    .map_or_else(|| json!({"id":id}), |response| response(&id));
                serde_json::to_writer(socket, &response).unwrap();
            }
        } else if let Some(data) = request.strip_prefix(b"note") {
            self.calls.push("edit");
            let (id, line) = std::str::from_utf8(data).unwrap().split_at(26);
            assert!(self.docs.contains_key(id));
            if !self.reject_edit {
                self.note = Some(line.into());
                serde_json::to_writer(
                    socket,
                    &json!({
                        "id": id, "fields": [{"id":"notesPlain","value":line}]
                    }),
                )
                .unwrap();
            }
        } else if request == b"list" {
            self.calls.push("list");
            let docs: Vec<_> = self
                .docs
                .iter()
                .map(|(id, body)| {
                    let vault = std::str::from_utf8(&body[4..36]).unwrap();
                    json!({"id":id, "title":format!("Kakikake Sync {vault}")})
                })
                .collect();
            serde_json::to_writer(socket, &docs).unwrap();
        } else if request.len() == 26 {
            self.calls.push("get");
            if let Some(body) = self.docs.get(std::str::from_utf8(request).unwrap()) {
                let mut data = body.clone();
                if self.mismatch {
                    data[50] ^= 1;
                }
                socket.write_all(&data).unwrap();
            }
        }
    }
}

struct Op {
    _dir: TempDir,
    exe: PathBuf,
    addr: SocketAddr,
    worker: Option<JoinHandle<()>>,
    store: Arc<Mutex<Store>>,
}

impl Drop for Op {
    fn drop(&mut self) {
        if let Ok(mut socket) = TcpStream::connect(self.addr) {
            let _ = socket.write_all(b"stop");
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Op {
    fn new() -> Self {
        static BINARY: OnceLock<Vec<u8>> = OnceLock::new();
        let dir = tempfile::tempdir().unwrap();
        let exe = mock_cli(&dir, "op", &BINARY);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let mut tag = [0; 16];
        getrandom::fill(&mut tag).unwrap();
        let mut info = addr.port().to_be_bytes().to_vec();
        info.extend_from_slice(&tag);
        fs::write(dir.path().join("endpoint"), info).unwrap();
        let store = Arc::new(Mutex::new(Store::default()));
        let docs = Arc::clone(&store);
        let worker = thread::spawn(move || {
            for incoming in listener.incoming() {
                let mut socket = incoming.unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Zeroizing::new(Vec::new());
                if (&socket).take(16 * 1024).read_to_end(&mut request).is_err() {
                    continue;
                }
                if *request == b"stop" {
                    return;
                }
                if let Some(data) = request.strip_prefix(&tag) {
                    docs.lock().unwrap().reply(data, &mut socket);
                }
            }
        });
        Self {
            _dir: dir,
            exe,
            addr,
            worker: Some(worker),
            store,
        }
    }

    fn args(&self) -> [&str; 6] {
        [
            "--op-account",
            ACCOUNT,
            "--op-vault",
            VAULT,
            "--op-exe",
            path(&self.exe),
        ]
    }

    fn calls(&self, expected: &[&str]) {
        let actual = std::mem::take(&mut self.store.lock().unwrap().calls);
        assert_eq!(actual, expected);
    }

    fn run(&self, pc: &Pc, args: &[&str], code: i32) -> Value {
        let answer = pc.cli(&[args, &self.args()].concat(), "", code);
        self.check_output(&answer);
        answer
    }

    fn register(&self, f: &Fixture, pc: &Pc, doc: Option<&str>, code: i32) -> Value {
        let action = if doc.is_some() { "join" } else { "init" };
        let mut args = vec![
            "vault",
            action,
            path(&pc.root),
            "--device",
            action,
            "--git",
            path(&f.remote),
        ];
        if let Some(doc) = doc {
            args.extend(["--op-document", doc]);
        }
        self.run(pc, &args, code)
    }

    fn detached(&self, pc: &Pc, args: &[&str], doc: &str, code: i32) -> Value {
        let answer = pc.detached(
            &[args, &self.args(), &["--op-document", doc]].concat(),
            code,
        );
        self.check_output(&answer);
        answer
    }

    // The GitHub tests exercise key handling without contacting Git or GitHub.
    fn without_git(&self, pc: &Pc, args: &[&str]) -> Value {
        let output = pc
            .command()
            .env("PATH", self.exe.parent().unwrap())
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        self.check_output(&value);
        value
    }

    fn github_init(&self, pc: &Pc, url: &str) -> Value {
        let mut args = vec![
            "vault",
            "init",
            path(&pc.root),
            "--device",
            "Source",
            "--git",
            url,
            "--private",
        ];
        args.extend(self.args());
        self.without_git(pc, &args)
    }

    fn check_output(&self, answer: &Value) {
        let data = answer.to_string();
        assert!(!data.contains("private-mock-op") && !data.contains("KKR1"));
    }
}

#[test]
fn one_document_joins_another_device_and_is_not_needed_for_regular_sync() {
    let f = Fixture::new();
    let op = Op::new();
    let a = f.pc("端末A");
    let b = f.pc("端末B");
    let created = op.register(&f, &a, None, 0);
    let id = document(&created);
    op.calls(&["create", "get"]);
    assert!(!f.key.exists());
    let first = a.create("memo.md", "作業中");
    a.run(&["sync"]);
    op.calls(&[]);
    let joined = op.register(&f, &b, Some(id), 0);
    assert_eq!(document(&joined), id);
    assert_eq!(joined["vault_id"], created["vault_id"]);
    op.calls(&["get"]);
    b.assert_text("memo.md", &first, "作業中");
    let next = b.append(&first, "追記");
    b.run(&["sync"]);
    a.run(&["sync"]);
    a.assert_text("memo.md", &next, "作業中\n追記");
    a.run(&["watch", "start"]);
    a.run(&["watch", "stop"]);
    op.check_output(&a.run(&["watch", "logs"]));
    op.calls(&[]);
    check_files(f.remote.parent().unwrap());
    for name in f.paths() {
        let data = f.git(&["show", &format!("refs/heads/kakikake-v1:{name}")]);
        let store = op.store.lock().unwrap();
        let recovery = &store.docs[id];
        assert!(
            !data
                .windows(recovery.len())
                .any(|w| w == recovery.as_slice())
        );
    }
}

#[test]
fn absent_or_wrong_document_never_registers_or_publishes() {
    let f = Fixture::new();
    let op = Op::new();
    let a = f.init();
    a.create("既存.md", "変更禁止");
    a.run(&["sync"]);
    let tip = f.tip();
    let b = f.pc("未参加");
    let other = Fixture::new();
    let unrelated = op.register(&other, &other.pc("別の端末"), None, 0);
    op.calls(&["create", "get"]);
    for (doc, code, error) in [
        (UNKNOWN, 7, "op_unavailable"),
        (document(&unrelated), 4, "verification_failed"),
    ] {
        let answer = op.register(&f, &b, Some(doc), code);
        assert_eq!(answer["error"]["code"], error);
        op.calls(&["get"]);
        assert!(fs::read_dir(&b.root).unwrap().next().is_none());
        b.fails(&["status"], "", 2, "invalid_argument");
        assert_eq!(f.tip(), tip);
    }
    let existing = f.join("ファイルで参加");
    assert_eq!(a.ids(), existing.ids());
    op.calls(&[]);
}

#[test]
fn invalid_ids_mixed_sources_and_missing_executable_leave_file_setup_available() {
    let f = Fixture::new();
    let op = Op::new();
    let a = f.pc("端末A");
    let git = ["--git", path(&f.remote)];
    a.local_init(
        &[&git[..], &op.args(), &["--key-file", path(&f.key)]].concat(),
        2,
    );
    let mut bad = op.args();
    bad[3] = "保管庫名";
    a.local_init(&[&git[..], &bad].concat(), 2);
    let mut missing = op.args();
    let absent = op.exe.with_file_name("missing.exe");
    missing[5] = path(&absent);
    let error = a.local_init(&[&git[..], &missing].concat(), 7);
    assert_eq!(error["error"]["code"], "op_unavailable");
    assert!(!a.home.exists() && !f.key.exists());
    assert!(f.git(&["for-each-ref"]).is_empty());
    a.register(&f, "init", &[], 0);
    assert!(f.key.is_file());
    op.calls(&[]);
}

#[test]
fn upload_matches_the_existing_key_and_never_reissues_it() {
    let f = Fixture::new();
    let op = Op::new();
    let a = f.init();
    let first = a.create("memo.md", "移行前");
    a.run(&["sync"]);
    let tip = f.tip();
    let original = Zeroizing::new(fs::read(&f.key).unwrap());
    let other = Fixture::new();
    other.init();
    let wrong = op.run(
        &a,
        &[
            "vault",
            "key-upload",
            "--key-file",
            path(&other.key),
            "--preview",
        ],
        4,
    );
    assert_eq!(wrong["error"]["code"], "verification_failed");
    let upload = ["vault", "key-upload", "--key-file", path(&f.key)];
    let offer = op.run(&a, &[&upload[..], &["--preview"]].concat(), 0);
    op.calls(&[]);
    let token = offer["confirmation_id"].as_str().unwrap();
    let answer = op.run(&a, &[&upload[..], &["--confirm", token]].concat(), 0);
    let id = document(&answer);
    op.calls(&["create", "get"]);
    assert!(op.store.lock().unwrap().docs[id] == original);
    assert!(fs::read(&f.key).unwrap() == *original);
    assert_eq!(f.tip(), tip);
    let b = f.pc("移行後");
    op.register(&f, &b, Some(id), 0);
    op.calls(&["get"]);
    b.assert_text("memo.md", &first, "移行前");
}

#[test]
fn lost_upload_reply_can_be_checked_without_creating_a_second_document() {
    let f = Fixture::new();
    let a = f.init();
    let op = Op::new();
    let upload = ["vault", "key-upload", "--key-file", path(&f.key)];
    let plan = op.run(&a, &[&upload[..], &["--preview"]].concat(), 0);
    let token = plan["confirmation_id"].as_str().unwrap();
    let confirm = [&upload[..], &["--confirm", token]].concat();
    op.store.lock().unwrap().lose_reply = true;
    let error = op.run(&a, &confirm, 7);
    assert_eq!(error["error"]["code"], "op_unconfirmed");
    assert!(
        error["error"]["next"]
            .as_str()
            .unwrap()
            .contains("--op-document")
    );
    op.run(&a, &confirm, 5);
    op.calls(&["create"]);
    let id = op.store.lock().unwrap().docs.keys().next().unwrap().clone();
    let check = [&upload[..], &op.args(), &["--op-document", &id]].concat();
    assert_eq!(document(&a.confirm(&check)), id);
    op.calls(&["get"]);
    assert!(f.key.is_file());
}

#[test]
fn invalid_or_ambiguous_create_reply_cannot_confirm_or_publish() {
    let responses: [fn(&str) -> Value; 4] = [
        |_| json!({"vaultUuid": VAULT}),
        |_| json!({"uuid":"invalid"}),
        |id| json!({"id":id,"uuid":UNKNOWN}),
        |id| json!({"uuid":id,"vaultUuid":UNKNOWN}),
    ];
    for response in responses {
        let f = Fixture::new();
        let op = Op::new();
        let a = f.pc("端末A");
        op.store.lock().unwrap().create_response = Some(response);
        let failure = op.register(&f, &a, None, 7);
        assert_eq!(failure["error"]["code"], "op_unconfirmed");
        op.calls(&["create"]);
        assert!(f.git(&["for-each-ref"]).is_empty());
    }
}

#[test]
fn missing_create_reply_or_mismatched_readback_requires_matching_the_existing_document() {
    for mismatch in [false, true] {
        let f = Fixture::new();
        let op = Op::new();
        let a = f.pc("端末A");
        op.store.lock().unwrap().lose_reply = !mismatch;
        op.store.lock().unwrap().mismatch = mismatch;
        let failure = op.register(&f, &a, None, 7);
        assert_eq!(failure["error"]["code"], "op_unconfirmed");
        assert!(failure.to_string().contains("retry"));
        if mismatch {
            op.calls(&["create", "get"]);
        } else {
            op.calls(&["create"]);
        }
        let id = op.store.lock().unwrap().docs.keys().next().unwrap().clone();
        op.store.lock().unwrap().mismatch = false;
        op.store.lock().unwrap().lose_reply = false;
        a.cli(&["vault", "retry"], "", 7);
        op.calls(&[]);
        assert!(f.git(&["for-each-ref"]).is_empty());
        check_files(f.remote.parent().unwrap());
        let resumed = a.run(&[
            "vault",
            "retry",
            "--op-document",
            &id,
            "--op-exe",
            path(&op.exe),
        ]);
        assert_eq!(document(&resumed), id);
        op.calls(&["get"]);
        assert_eq!(f.paths(), ["head"]);
    }
}

#[test]
fn explicit_create_after_cancellation_reuses_the_original_vault() {
    let f = Fixture::new();
    let op = Op::new();
    let a = f.pc("端末A");
    op.store.lock().unwrap().reject_create = true;
    let failure = op.register(&f, &a, None, 7);
    op.calls(&["create"]);
    assert_eq!(failure["error"]["code"], "op_unconfirmed");
    assert!(f.git(&["for-each-ref"]).is_empty());
    op.store.lock().unwrap().reject_create = false;
    let resumed = a.run(&["vault", "retry", "--op-create", "--op-exe", path(&op.exe)]);
    assert_eq!(resumed["vault_id"], failure["vault_id"]);
    op.calls(&["create", "get"]);
    let store = op.store.lock().unwrap();
    assert!(store.docs[document(&resumed)] == *store.rejected.as_ref().unwrap());
    assert_eq!(f.paths(), ["head"]);
}

#[test]
fn backup_documents_are_independent_and_restore_without_registration() {
    let f = Fixture::new();
    let op = Op::new();
    let a = f.pc("端末A");
    let sync = op.register(&f, &a, None, 0);
    let first = a.create("memo.md", "保存済み");
    a.run(&["sync"]);
    op.calls(&["create", "get"]);
    let root = f.remote.parent().unwrap();
    let backup = |name: &str| {
        let dest = root.join(name);
        let args = ["backup", "create", "--to", path(&dest)];
        let plan = op.run(&a, &[&args[..], &["--preview"]].concat(), 0);
        op.calls(&[]);
        let token = plan["confirmation_id"].as_str().unwrap();
        let created = op.run(&a, &[&args[..], &["--confirm", token]].concat(), 0);
        op.calls(&["create", "get"]);
        assert_eq!(plan["backup_id"], created["backup_id"]);
        (dest, created)
    };
    let (dir, one) = backup("バックアップ1");
    let (_, two) = backup("バックアップ2");
    let id = document(&one);
    assert_ne!(id, document(&two));
    assert_ne!(id, document(&sync));
    let fresh = f.pc("復元用");
    let verify = ["backup", "verify", "--from", path(&dir)];
    let checked = op.detached(&fresh, &verify, id, 0);
    assert_eq!(checked["complete"], true);
    assert_eq!(checked["backup_id"], one["backup_id"]);
    assert_eq!(document(&checked), id);
    let out = root.join("復元先");
    let restore = ["restore", "--from", path(&dir), "--to", path(&out)];
    for wrong in [document(&two), document(&sync)] {
        let error = op.detached(&fresh, &restore, wrong, 4);
        assert_eq!(error["error"]["code"], "verification_failed");
        assert!(!out.exists());
    }
    let restored = op.detached(&fresh, &restore, id, 0);
    assert_eq!(restored["sync_started"], false);
    assert_eq!(restored["items"][0]["ref"], first);
    assert_eq!(fs::read_to_string(out.join("memo.md")).unwrap(), "保存済み");
    assert!(!fresh.home.exists());
    op.calls(&["get", "get", "get", "get"]);
    let tip = f.tip();
    let cloud = root.join("同期先から復元");
    let from_cloud = [
        "restore",
        "--from",
        "cloud",
        "--git",
        path(&f.remote),
        "--to",
        path(&cloud),
    ];
    let data = op.detached(&fresh, &from_cloud, document(&sync), 0);
    assert_eq!(data["items"][0]["ref"], first);
    assert_eq!(f.tip(), tip);
    op.calls(&["get"]);
    check_files(root);
}

#[test]
fn lost_backup_reply_leaves_a_verifiable_encrypted_backup_and_recovery_step() {
    let tmp = tempfile::tempdir().unwrap();
    let a = Pc::local(&tmp);
    a.local_init(&[], 0);
    let first = a.create("memo.md", "保存済み");
    let op = Op::new();
    let dir = tmp.path().join("バックアップ");
    let create = ["backup", "create", "--to", path(&dir)];
    let plan = op.run(&a, &[&create[..], &["--preview"]].concat(), 0);
    let token = plan["confirmation_id"].as_str().unwrap();
    op.store.lock().unwrap().lose_reply = true;
    let error = op.run(&a, &[&create[..], &["--confirm", token]].concat(), 7);
    assert_eq!(error["error"]["code"], "op_unconfirmed");
    let backup_id = error["backup_id"].as_str().unwrap();
    assert!(dir.join(format!("backup-{backup_id}.kk")).is_file());
    assert!(
        error["next_step"]
            .as_str()
            .unwrap()
            .contains("backup verify")
    );
    let doc = op.store.lock().unwrap().docs.keys().next().unwrap().clone();
    let checked = op.detached(&a, &["backup", "verify", "--from", path(&dir)], &doc, 0);
    assert_eq!(checked["backup_id"], backup_id);
    assert_eq!(checked["items"][0]["ref"], first);
    // フォルダを退避しても、同じ確認IDで同じバックアップIDを再発行しない。
    fs::rename(&dir, tmp.path().join("退避")).unwrap();
    op.run(&a, &[&create[..], &["--confirm", token]].concat(), 5);
    assert!(!dir.exists());
    op.calls(&["create", "get"]);
    check_files(tmp.path());
}

#[test]
fn github_sync_document_contains_a_portable_join_command_even_before_initial_push() {
    for (url, ssh, reject, uuid) in [
        ("https://github.com/example/notes.git", "", false, false),
        ("https://github.com/example/notes.git", "", false, true),
        ("git@github.com:example/notes.git", " --ssh", true, true),
        (
            "ssh://git@github.com/example/notes.git",
            " --ssh",
            false,
            true,
        ),
    ] {
        let f = Fixture::new();
        let (a, b) = (f.pc("A"), f.pc("B"));
        let op = Op::new();
        op.store.lock().unwrap().reject_edit = reject;
        if uuid {
            op.store.lock().unwrap().create_response =
                Some(|id| json!({"uuid":id,"vaultUuid":VAULT}));
        }
        let out = op.github_init(&a, url);
        assert_eq!(out["op_note_saved"], !reject, "{out}");
        let id = document(&out);
        op.calls(&["create", "get", "edit"]);
        let note = op.store.lock().unwrap().note.clone();
        let options = format!(
            "--github https://github.com/example/notes{ssh} --1password --op-account {ACCOUNT} --op-vault {VAULT} --op-document {id}"
        );
        let unix = format!(r#"kakikake setup join "$HOME/作業 ノート A" {options}"#);
        let windows = format!(r#"kakikake setup join "$HOME\作業 ノート A" {options}"#);
        let command = if reject {
            assert!(note.is_none());
            out["join_command"].as_str().unwrap()
        } else {
            assert!(out.get("join_command").is_none());
            let markdown = note.as_deref().unwrap();
            assert!(markdown.starts_with("## 別の端末で同期に参加\n"));
            assert!(markdown.contains("ホームの `作業 ノート A`"));
            assert!(!markdown.contains(path(&a.root)));
            assert!(
                markdown.contains(&format!("### Windows（PowerShell）\n\n```\n{windows}\n```"))
            );
            assert!(markdown.contains(&format!(
                "### Linux / macOS（bash・zsh）\n\n```\n{unix}\n```"
            )));
            assert_eq!(markdown.matches("kakikake setup join").count(), 2);
            markdown
                .lines()
                .find(|l| l.starts_with(r#"kakikake setup join "$HOME/"#))
                .unwrap()
        };
        assert_eq!(command, unix);
        let mut args = vec!["setup", "join", path(&b.root)];
        args.extend(
            command
                .rsplit_once("\" ")
                .unwrap()
                .1
                .split_ascii_whitespace(),
        );
        args.push("--dry-run");
        let plan = op.without_git(&b, &args);
        assert_eq!(plan["operation"], "join", "{plan}");
        assert_eq!(plan["github"], "example/notes");
        assert_eq!(plan["github_url"], "https://github.com/example/notes");
        assert_eq!(
            plan["git_protocol"],
            if ssh.is_empty() { "https" } else { "ssh" }
        );
        assert_eq!(plan["watch"], false);
        op.calls(&[]);
    }
}

#[test]
fn recovered_github_document_reports_a_join_command_without_editing_notes() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    let op = Op::new();
    op.store.lock().unwrap().lose_reply = true;
    let init = op.github_init(&pc, "https://github.com/example/notes.git");
    assert_eq!(init["error"]["code"], "op_unconfirmed");
    op.calls(&["create"]);
    let id = {
        let mut store = op.store.lock().unwrap();
        store.note = Some("user note".into());
        store.docs.keys().next().unwrap().clone()
    };
    let retry = op.without_git(
        &pc,
        &[
            "--vault",
            path(&pc.root),
            "vault",
            "retry",
            "--op-document",
            &id,
            "--op-exe",
            path(&op.exe),
        ],
    );
    op.calls(&["get"]);
    assert_eq!(op.store.lock().unwrap().note.as_deref(), Some("user note"));
    assert_eq!(retry["op_note_saved"], false);
    assert_eq!(
        retry["join_command"],
        format!(
            r#"kakikake setup join "$HOME/作業ノート" --github https://github.com/example/notes --1password --op-account {ACCOUNT} --op-vault {VAULT} --op-document {id}"#
        )
    );
}

#[test]
fn guided_setup_recovers_lost_reply_and_joins_without_copying_ids() {
    let f = Fixture::new();
    let (a, b) = (f.pc("A"), f.pc("B"));
    let op = Op::new();
    op.store.lock().unwrap().lose_reply = true;
    fs::write(a.root.join("test.md"), "hello").unwrap();
    let options = [
        "--git",
        path(&f.remote),
        "--1password",
        "--op-exe",
        path(&op.exe),
        "--non-interactive",
    ];
    let init = [&["setup", "init", path(&a.root)][..], &options].concat();
    let pending = a.detached(&init, 5);
    assert_eq!(pending["step"], "include_existing");
    assert_eq!(pending["next_action"]["command"], "setup init");
    let init = [init.as_slice(), &["--include-existing"]].concat();
    let plan = a.detached(&[init.as_slice(), &["--dry-run"]].concat(), 0);
    assert_eq!(plan["existing_files"], 1);
    assert!(!a.home.exists());
    op.calls(&[]);
    let result = a.detached(&init, 0);
    assert_eq!(result["status"], "ready");
    assert_eq!(result["recorded"], 1);
    document(&result);
    op.calls(&["create", "list", "get"]);
    assert_eq!(a.detached(&init, 0)["vault_id"], result["vault_id"]);
    op.calls(&[]);
    let join = [&["setup", "join", path(&b.root)][..], &options].concat();
    let duplicate = "e".repeat(26);
    {
        let mut store = op.store.lock().unwrap();
        let bytes = store.docs[document(&result)].clone();
        store.docs.insert(duplicate.clone(), bytes);
    }
    assert_eq!(b.detached(&join, 5)["step"], "find_document");
    op.calls(&["list", "get", "get"]);
    op.store.lock().unwrap().docs.remove(&duplicate);
    let joined = b.detached(&join, 0);
    assert_eq!(joined["vault_id"], result["vault_id"]);
    assert_eq!(fs::read(b.root.join("test.md")).unwrap(), b"hello");
    op.calls(&["list", "get", "get"]);
}

#[test]
fn setup_resume_only_recreates_after_explicit_request_and_rechecks_absence() {
    let f = Fixture::new();
    let a = f.pc("A");
    let op = Op::new();
    op.store.lock().unwrap().reject_create = true;
    let opts = ["--op-exe", path(&op.exe)];
    let init = [
        &[
            "setup",
            "init",
            path(&a.root),
            "--github",
            "example/repo",
            "--1password",
            "--git",
            path(&f.remote),
        ][..],
        &opts,
    ]
    .concat();
    assert_eq!(a.detached(&init, 2)["error"]["code"], "invalid_argument");
    let init = [
        &[
            "setup",
            "init",
            path(&a.root),
            "--1password",
            "--git",
            path(&f.remote),
        ][..],
        &opts,
    ]
    .concat();
    let err = a.detached(&init, 7);
    assert_eq!(err["status"], "interrupted");
    assert_eq!(err["next_action"]["command"], "setup resume");
    op.calls(&["create", "list"]);
    let pending = a.detached(&["setup", "status", path(&a.root)], 0);
    assert_eq!(pending["step"], "verify_1password");
    assert!(
        pending["op_title"]
            .as_str()
            .unwrap()
            .starts_with("Kakikake Sync ")
    );
    let resume = [&["setup", "resume", path(&a.root)][..], &opts].concat();
    a.detached(&resume, 7);
    op.calls(&["list"]);
    op.store.lock().unwrap().reject_create = false;
    let ready = a.detached(&[resume.as_slice(), &["--op-create"]].concat(), 0);
    assert_eq!(ready["status"], "ready");
    op.calls(&["list", "create", "get"]);
}

#[test]
fn setup_local_status_watch_and_archival_reset() {
    let f = Fixture::new();
    let a = f.pc("A");
    let root = path(&a.root);
    assert_eq!(
        a.detached(&["setup", "--non-interactive"], 5)["command"],
        "setup"
    );
    let created = a.detached(&["setup", "init", root, "--watch"], 0);
    let status = a.detached(&["setup", "status", root], 0);
    a.run(&["watch", "stop"]);
    assert_eq!(created["watching"], true);
    assert_eq!(status["watching"], true);
    let plan = a.detached(&["setup", "reset", root, "--dry-run"], 0);
    assert_eq!(plan["vault_id"], created["vault_id"]);
    a.detached(&["setup", "reset", root, "--yes"], 5);
    a.detached(&["setup", "reset", root, "--yes", "--vault-id", "wrong"], 6);
    let archived = a.detached(
        &[
            "setup",
            "reset",
            root,
            "--yes",
            "--vault-id",
            plan["vault_id"].as_str().unwrap(),
        ],
        0,
    );
    assert!(
        Path::new(archived["archive"].as_str().unwrap())
            .join("ledger.db")
            .is_file()
    );
    assert!(a.root.is_dir());
    assert_eq!(a.detached(&["vault", "list"], 0)["items"], json!([]));
}

fn document(answer: &Value) -> &str {
    assert_eq!(answer["op_account"], ACCOUNT);
    assert_eq!(answer["op_vault"], VAULT);
    let id = answer["op_document"].as_str().unwrap();
    assert_eq!(id.len(), 26);
    id
}

fn check_files(dir: &Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let item = entry.unwrap();
        if item.file_type().unwrap().is_dir() {
            check_files(&item.path());
        } else {
            let data = fs::read(item.path()).unwrap();
            assert!(!data.starts_with(b"KKR1"));
            assert!(!String::from_utf8_lossy(&data).contains("private-mock-op"));
        }
    }
}
