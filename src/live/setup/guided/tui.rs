//! Only the explicit wizard and interactive choices own the terminal. No key material
//! passes through these widgets. Restore cooked mode before running external tools.
use super::*;
mod prompt;
pub(super) use prompt::choose;
use prompt::input;

fn yes(title: &str) -> Result<bool> {
    Ok(choose(
        title,
        &[text("はい", "Yes").into(), text("いいえ", "No").into()],
    )? == 0)
}

pub(super) fn include(count: usize, sync: bool) -> Result<bool> {
    let detail = if sync {
        text(
            "今あるファイルも記録し、初回の同期で送信対象に含めます。",
            "Existing files will be recorded and included in the first sync.",
        )
    } else {
        text(
            "今あるファイルの内容を、この端末の最初の履歴として記録します。",
            "Their current contents will become the first local history entries.",
        )
    };
    Ok(choose(
        &format!(
            "{}  {count}{}\n{detail}",
            text(
                "このフォルダの既存ファイルを取り込みますか？",
                "Include existing files in this folder?"
            ),
            text(" 件", " files")
        ),
        &[
            text("取り込んで続ける", "Include and continue").into(),
            text("設定を中止する", "Cancel setup").into(),
        ],
    )? == 0)
}

fn opt_in(title: &str) -> Result<bool> {
    Ok(choose(
        title,
        &[text("いいえ", "No").into(), text("はい", "Yes").into()],
    )? == 1)
}

pub(super) fn recreate(vault: &str) -> Result<bool> {
    opt_in(&format!(
        "Kakikake Sync {vault}\n{}",
        text(
            "対象の Document が見つかりません。保管庫にないことを確認し、同じキーを保存しますか？",
            "No matching Document found. Have you confirmed it is absent and want to save the same key?",
        )
    ))
}

pub(super) fn reset(data: &Value) -> Result<bool> {
    let action = text(
        "この端末の登録と履歴を退避しますか？",
        "Archive this device's registration and history?",
    );
    opt_in(&format!(
        "{action}\n{}",
        data["vault_root"].as_str().unwrap_or_default()
    ))
}

pub(super) fn confirm(summary: &Value) -> Result<bool> {
    println!(
        "\n{}\n{}",
        text("設定内容の確認", "Review your settings"),
        report(summary).trim_end()
    );
    yes(text(
        "この内容で設定を開始しますか？\nここで「いいえ」を選ぶと、登録せずに終了します。",
        "Apply these settings?\nChoose No to exit without registering this folder.",
    ))
}

fn repository_name(folder: &Path, host: &str) -> Result<hosts::Repository> {
    let source = choose(
        &format!(
            "{}\n{host}  {}",
            text(
                "同期先のリポジトリをどう指定しますか？",
                "How would you like to select a repository?"
            ),
            text(
                "暗号化した記録を非公開リポジトリに保存します。",
                "Encrypted records will go into a private repository."
            )
        ),
        &[
            text("非公開リポジトリから選ぶ", "Choose a private repository").into(),
            text(
                "新しい非公開リポジトリを作成",
                "Create a private repository",
            )
            .into(),
            text(
                "URL または所有者名/リポジトリ名を入力",
                "Enter a URL or owner/repo",
            )
            .into(),
        ],
    )?;
    if source == 0 {
        eprintln!(
            "  {}",
            text(
                "非公開リポジトリを取得しています…",
                "Loading private repositories…"
            )
        );
        let mut names = github::repositories(host)?;
        if !names.is_empty() {
            names.push(
                text(
                    "一覧にない場合は手入力する",
                    "Enter a repository not listed here",
                )
                .into(),
            );
            let i = choose(
                text(
                    "どのリポジトリで同期しますか？\n選んだ後に既存の同期があるかを確認します。",
                    "Which repository should Kakikake use?\nKakikake will check it for an existing sync.",
                ),
                &names,
            )?;
            if i + 1 < names.len() {
                return github::destination(&names[i], host, false);
            }
        } else {
            eprintln!(
                "  {}",
                text(
                    "一覧に表示できる非公開リポジトリがありません。手入力で指定できます。",
                    "No private repositories to list. You can enter one manually."
                )
            );
        }
    }
    let default = if source == 1 {
        let user = github::login(host)?;
        let leaf = folder
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("notes");
        let name = format!("{user}/kakikake-{leaf}");
        let name = if hosts::Repository::input(&name, host).is_ok() {
            name
        } else {
            format!("{user}/kakikake-notes")
        };
        format!("https://{host}/{name}")
    } else {
        String::new()
    };
    let question = if source == 1 {
        text(
            "作成するリポジトリの名前を確認してください。\n下の URL は候補です。最後の確認までは作成しません。",
            "What should the new repository be called?\nEdit the suggested URL if needed. Creation waits for final confirmation.",
        )
    } else {
        text(
            "同期先のリポジトリを入力してください。\nブラウザーの URL か、所有者名/リポジトリ名を入力します。Git のクローン用 URL も使えます。",
            "Which repository should Kakikake use?\nPaste the page URL or enter owner/repo. Git clone URLs also work.",
        )
    };
    let raw = prompt::read_value(
        &format!(
            "{question}\n{}  https://{host}/owner/repo  ·  owner/repo",
            text("例", "Examples")
        ),
        &default,
    )?;
    let repo = github::destination(&raw, host, false)?;
    prompt::answer(&repo.web_url());
    Ok(repo)
}

fn target_prompt(target: &github::Target) -> (String, &'static str) {
    use github::Kind;
    let start = text(
        "このリポジトリで同期を始める",
        "Start sync in this repository",
    );
    let (description, action) = match target.kind {
        Kind::Missing => (
            text(
                "リポジトリが見つかりません。名前と権限を確認してください。\n作成は最後の確認後に行います。",
                "Repository not found. Check the name and access.\nCreation will wait for final confirmation.",
            ),
            text(
                "非公開で作成して同期を始める",
                "Create a private repository and start sync",
            ),
        ),
        Kind::Empty => (
            text(
                "空の非公開リポジトリです。",
                "This private repository is empty.",
            ),
            start,
        ),
        Kind::EmptyCommit => (
            text(
                "空の初回コミットだけがあります。同期用ブランチ kakikake-v1 を作成します。\n既存のブランチは変更しません。",
                "Only an empty initial commit exists. Sync will use a new kakikake-v1 branch.\nThe existing branch will stay unchanged.",
            ),
            start,
        ),
        Kind::WithContent => (
            text(
                "既存のファイルや履歴があります。同期用ブランチ kakikake-v1 を新しく作成します。\n既存のブランチとタグは変更しません。共有相手や Actions の設定を確認してください。",
                "This repository has files or history. Sync will use a new kakikake-v1 branch.\nExisting branches and tags will stay unchanged. Check collaborators and Actions settings.",
            ),
            start,
        ),
        Kind::SyncBranch => (
            text(
                "同期用ブランチ kakikake-v1 が見つかりました。\nお持ちの同期キーで確認してから参加します。",
                "Found the kakikake-v1 branch. Your existing sync key will be verified before joining.",
            ),
            text("既存の同期に参加する", "Join the existing sync"),
        ),
    };
    (
        format!("GitHub   {}\n{description}", target.repository.web_url()),
        action,
    )
}

pub(super) fn accept_target(target: &github::Target, allow_change: bool) -> Result<bool> {
    let (title, action) = target_prompt(target);
    let mut choices = vec![action.to_owned()];
    if allow_change {
        choices.push(text("別のリポジトリを選ぶ", "Choose another repository").into());
    }
    choices.push(text("キャンセル", "Cancel").into());
    match choose(&title, &choices)? {
        0 => Ok(true),
        1 if allow_change => Ok(false),
        _ => Err(Error::Confirm),
    }
}

fn repository(plan: &mut Plan) -> Result<bool> {
    eprintln!(
        "  {}",
        text(
            "GitHub CLI でログイン中のサーバーを確認しています…",
            "Checking servers signed in with GitHub CLI…"
        )
    );
    let servers = hosts::hosts(None)?;
    loop {
        let host = if servers.len() > 1 {
            let i = choose(
                text(
                    "どの GitHub サーバーを使いますか？\nGitHub CLI でログイン中のサーバーから選んでください。",
                    "Which GitHub server should Kakikake use?\nChoose a server signed in with GitHub CLI.",
                ),
                &servers,
            )?;
            &servers[i]
        } else {
            &servers[0]
        };
        let candidate = repository_name(&plan.folder, host);
        let inspected = match &candidate {
            Err(error) => Err(*error),
            Ok(repo) if !servers.contains(&repo.host) => Err(Error::GitHubLogin),
            Ok(repo) => {
                eprintln!(
                    "  {}  {}",
                    text("同期先を確認しています…", "Checking repository…"),
                    repo.web_url()
                );
                github::inspect_signed_in(repo)
            }
        };
        let target = match inspected {
            Ok(target) => target,
            Err(
                error @ (Error::GitHubPrivate
                | Error::GitHubChanged
                | Error::GitHubLogin
                | Error::Invalid),
            ) => {
                let message = if error == Error::GitHubLogin {
                    login_hint(Some(candidate.as_ref().map_or(host, |r| &r.host)))
                } else if error == Error::Invalid {
                    text(
                        "GitHub の所有者名/リポジトリ名、または URL を入力してください。",
                        "Enter a GitHub owner/repo or repository URL.",
                    )
                    .to_owned()
                } else {
                    error.info().2.to_owned()
                };
                let choice = choose(
                    &message,
                    &[
                        text("別のリポジトリを選ぶ", "Choose another repository").into(),
                        text("キャンセル", "Cancel").into(),
                    ],
                )?;
                if choice == 0 {
                    continue;
                }
                return Err(Error::Confirm);
            }
            Err(error) => return Err(error),
        };
        if !accept_target(&target, true)? {
            continue;
        }
        let join = target.join();
        plan.github = Some(target.repository.git_url());
        plan.selected = Some(target);
        return Ok(join);
    }
}

fn registered_folder() -> Result<PathBuf> {
    let mut roots = Vec::new();
    for dir in ledger::registered_dirs()? {
        roots.push(ledger::registered_state(&dir)?.root);
    }
    if roots.is_empty() {
        return Err(Error::NoVault);
    }
    roots.sort();
    let i = choose(
        text(
            "どのフォルダの設定を管理しますか？\nこの端末で登録済みのフォルダから選んでください。",
            "Which folder would you like to manage?\nChoose a folder registered on this device.",
        ),
        &roots,
    )?;
    Ok(roots.swap_remove(i).into())
}

fn manage() -> Result<Action> {
    let mode = choose(
        text(
            "どの操作を行いますか？\n中断した設定の再開や、接続先の確認ができます。",
            "What would you like to do?\nYou can resume an interrupted setup or check connections.",
        ),
        &[
            text("登録状況を確認する", "Show registration status").into(),
            text("中断した設定を再開する", "Resume setup").into(),
            text("接続を診断する", "Check connections").into(),
            text(
                "この端末の登録と履歴を退避する",
                "Archive local registration and history",
            )
            .into(),
        ],
    )?;
    if mode == 2 {
        return Ok(Action::Doctor { op_exe: None });
    }
    let folder = registered_folder()?;
    Ok(match mode {
        0 => Action::Status { folder },
        1 => Action::Resume {
            folder,
            watch: false,
            op_exe: None,
            op_document: None,
            op_create: false,
        },
        _ => Action::Reset {
            folder,
            vault_id: None,
        },
    })
}

pub(super) fn wizard(session: &mut Session) -> Result<Action> {
    println!("Kakikake setup");
    let mode = choose(
        text(
            "どのように使いますか？\n初めての同期も、別の端末からの参加も「GitHub で同期する」を選びます。",
            "How will you use Kakikake?\nChoose Sync with GitHub on both the first device and any device that joins later.",
        ),
        &[
            text("GitHub で同期する", "Sync with GitHub").into(),
            text("この端末だけで記録する", "Record locally").into(),
            text("設定を管理する", "Manage settings").into(),
        ],
    )?;
    if mode == 2 {
        return manage();
    }
    prompt::section(1, text("フォルダと端末", "Folder and device"));
    let folder = PathBuf::from(input(
        if mode == 0 {
            text(
                "どのフォルダのファイルを記録・同期しますか？\nこの端末でファイルを保存する場所です。参加時は空のフォルダがおすすめです。\nコマンドを実行したフォルダを使う場合は、そのまま Enter を押してください。",
                "Which folder should Kakikake record and sync?\nThis is where files will be saved on this device. Use an empty folder when joining an existing sync.\nPress Enter to use the folder where you ran this command.",
            )
        } else {
            text(
                "どのフォルダのファイルを記録しますか？\nこのフォルダ内の変更履歴をこの端末に保存します。\nコマンドを実行したフォルダを使う場合は、そのまま Enter を押してください。",
                "Which folder should Kakikake record?\nChanges to files in this folder will be recorded on this device.\nPress Enter to use the folder where you ran this command.",
            )
        },
        &env::current_dir()?.to_string_lossy(),
    )?);
    session.step = "registration";
    if ledger::directory(&root_path(&folder)?)?.is_dir() {
        let action = choose(
            text(
                "このフォルダはこの端末に登録済みです。",
                "This folder is already registered on this device.",
            ),
            &[
                text("登録状況を確認する", "Show registration status").into(),
                text("中断した設定を再開する", "Resume setup").into(),
                text("キャンセル", "Cancel").into(),
            ],
        )?;
        return match action {
            0 => Ok(Action::Status { folder }),
            1 => Ok(Action::Resume {
                folder,
                watch: false,
                op_exe: None,
                op_document: None,
                op_create: false,
            }),
            _ => Err(Error::Confirm),
        };
    }
    let mut plan = Plan {
        folder,
        device: Some(input(
            text(
                "この端末を履歴にどんな名前で表示しますか？\n変更した端末を見分けるための名前です。初期値のままでも使えます。",
                "What name should identify this device in history?\nUse a name that helps you recognize its changes, or accept the default.",
            ),
            platform(),
        )?),
        ..Default::default()
    };
    prompt::section(
        2,
        if mode == 0 {
            text("同期と自動記録", "Sync and automatic recording")
        } else {
            text("自動記録", "Automatic recording")
        },
    );
    let mut join = false;
    if mode == 0 {
        session.step = "github";
        join = repository(&mut plan)?;
        session.step = "options";
        plan.one_password = choose(
            if join {
                text(
                    "同期キーはどこに保存しましたか？\n最初の端末で保存したキーで、同期するファイルを復号します。",
                    "Where did you save the sync key?\nUse the original key from the first device to decrypt the synced files.",
                )
            } else {
                text(
                    "同期キーをどこに保存しますか？\n別の端末から参加するときに必要です。1Password を選ぶと参加コマンドもメモに保存します。",
                    "Where should Kakikake save the sync key?\nYou will need it on other devices. With 1Password, the join commands also go into the item’s notes.",
                )
            },
            &["1Password".into(), text("キーファイル", "Key file").into()],
        )? == 0;
        if !plan.one_password {
            let question = if join {
                text(
                    "同期キーのファイルはどこにありますか？\n最初の端末からコピーした .recovery ファイルのパスを入力してください。",
                    "Where is the sync key file?\nEnter the path to the .recovery file copied from the first device.",
                )
            } else {
                text(
                    "新しい同期キーをどこに保存しますか？\n同期するフォルダの外に、まだ存在しないファイル名まで含めて指定してください。",
                    "Where should Kakikake create the sync key file?\nEnter a new file path outside the folder you are syncing.",
                )
            };
            plan.key_file = Some(input(question, "")?.into());
        }
    }
    plan.watch = yes(if mode == 0 {
        text(
            "設定後も自動で記録・同期しますか？\n「はい」で変更を自動で記録・同期します。「いいえ」でも初回は同期します。",
            "Keep recording and syncing automatically?\nYes starts a background watcher. No still runs the first sync.",
        )
    } else {
        text(
            "設定後も自動で記録しますか？\n「はい」でバックグラウンド監視を開始します。後から kakikake watch start でも開始できます。",
            "Keep recording changes automatically?\nYes starts a background watcher. You can also run kakikake watch start later.",
        )
    })?;
    prompt::section(3, text("最終確認", "Final review"));
    Ok(if join {
        Action::Join {
            plan,
            git_only: false,
            private: false,
        }
    } else {
        Action::Init(plan)
    })
}

pub(super) fn report(data: &Value) -> String {
    let mut out = String::new();
    for (field, ja, en) in [
        ("status", "状態", "Status"),
        ("operation", "操作", "Operation"),
        ("vault_root", "フォルダ", "Folder"),
        ("device", "端末", "Device"),
        ("github_url", "GitHub", "GitHub"),
        ("git_only", "Git のみで参加", "Join through Git only"),
        ("github_cli", "GitHub CLI（gh）", "GitHub CLI (gh)"),
        (
            "github",
            "GitHub ログイン確認済み",
            "GitHub sign-in verified",
        ),
        ("github_hosts", "ログイン中のサーバー", "Signed-in servers"),
        ("github_state", "同期ブランチ", "Sync branch"),
        (
            "create_private_repo",
            "非公開リポジトリ作成",
            "Create private repository",
        ),
        ("git", "Git", "Git"),
        ("existing_files", "既存ファイル", "Existing files"),
        ("one_password", "1Password", "1Password"),
        (
            "op_account",
            "1Password アカウント ID",
            "1Password account ID",
        ),
        ("op_vault", "1Password 保管庫 ID", "1Password vault ID"),
        ("op_document", "Document ID", "Document ID"),
        ("op_title", "Document 名", "Document title"),
        ("key_file", "キーファイル", "Key file"),
        ("vault_id", "Vault ID", "Vault ID"),
        ("recorded", "記録件数", "Recorded"),
        ("watch", "自動記録", "Start watcher"),
        ("watching", "自動記録中", "Watching"),
        ("archive", "退避先", "Archive"),
    ] {
        if field == "create_private_repo" && data["github"].is_null() {
            continue;
        }
        if field == "github" && !data[field].is_boolean() {
            continue;
        }
        let (ja, en) = if field == "vault_root" && data["operation"] == "join" {
            ("この端末の保存先", "Destination on this device")
        } else {
            (ja, en)
        };
        let value = match &data[field] {
            Value::Array(servers) if field == "github_hosts" => {
                if servers.is_empty() {
                    continue;
                }
                servers
                    .iter()
                    .filter_map(Value::as_str)
                    .map(safe)
                    .collect::<Vec<_>>()
                    .join(", ")
            }
            Value::Null => continue,
            Value::String(s) if field == "github_state" => if s == "sync_branch" {
                text("kakikake-v1（参加）", "kakikake-v1 (join)")
            } else {
                text("kakikake-v1（新規作成）", "kakikake-v1 (create)")
            }
            .to_owned(),
            Value::String(s) if matches!(field, "status" | "operation") => match s.as_str() {
                "planned" => text("実行予定", "Planned"),
                "ready" => text("設定済み", "Ready"),
                "interrupted" => text("設定中断", "Interrupted"),
                "diagnosed" => text("診断完了", "Checks complete"),
                "archived" => text("退避済み", "Archived"),
                "init" => text("新規登録", "Initialize"),
                "join" => text("既存の同期に参加", "Join"),
                "reset" => text("登録を退避", "Archive"),
                _ => continue,
            }
            .to_owned(),
            Value::String(s) => safe(s),
            Value::Bool(true) => text("はい", "Yes").to_owned(),
            Value::Bool(false) => text("いいえ", "No").to_owned(),
            v => v.to_string(),
        };
        out.push_str(&format!("{}  {value}\n", text(ja, en)));
    }
    if let Some(hint) = data["github_hint"].as_str() {
        out.push_str(hint);
        out.push('\n');
    }
    if let Some(saved) = data["op_note_saved"].as_bool() {
        out.push_str(&one_password::note_message(
            saved,
            data["join_command"].as_str(),
        ));
    }
    if data["next_action"]["command"] == "setup resume" {
        out.push_str(text(
            "kakikake setup resume <フォルダ> で再開できます。\n",
            "Run kakikake setup resume <folder> to continue.\n",
        ));
    }
    out
}

fn login_hint(host: Option<&str>) -> String {
    let command = format!("gh auth login --hostname {}", host.unwrap_or(hosts::PUBLIC));
    let intro = text(
        "この端末でログインしてから、先ほどの kakikake コマンドをもう一度実行してください。",
        "Sign in on this device, then run the same kakikake command again.",
    );
    if host.is_some() {
        return format!("{intro}\n{command}");
    }
    let enterprise = text(
        "社内サーバーを使う場合は github.com をそのホスト名に置き換えてください。",
        "For GitHub Enterprise Server, replace github.com with your server's hostname.",
    );
    format!("{intro}\n{enterprise}\n{command}")
}

pub(super) fn hint(step: &str, error: Error, repo: Option<&hosts::Repository>) -> String {
    match (step, error) {
        (_, Error::GitHubLogin) => return login_hint(repo.map(|r| r.host.as_str())),
        (_, Error::GitHubStatus) | ("github", Error::Auth) => {
            let cmd = match repo {
                Some(r) => format!("gh auth status --hostname {}", r.host),
                None => "gh auth status".to_owned(),
            };
            return format!(
                "{}\n{cmd}",
                text(
                    "通信環境と GitHub CLI のログイン状態を確認してください。",
                    "Check your connection and GitHub CLI sign-in status.",
                )
            );
        }
        ("initial_sync" | "find_document", Error::Auth | Error::Offline) => {
            if let Some(repo) = repo {
                return format!(
                    "{}\ngit ls-remote {} HEAD",
                    text(
                        "次のコマンドで Git から読み取れるか確認してください。送信には書き込み権限も必要です。",
                        "Check Git read access with this command. Pushing also requires write access.",
                    ),
                    repo.git_url()
                );
            }
        }
        _ => {}
    }
    static_hint(step, error).to_owned()
}

fn static_hint(step: &str, error: Error) -> &'static str {
    match error {
        Error::GitHubCliMissing => {
            return text(
                "https://cli.github.com/ から GitHub CLI をインストールし、gh --version で確認してください。",
                "Install GitHub CLI from https://cli.github.com/ and check it with gh --version.",
            );
        }
        Error::GitHubRepositoryNotEmpty => {
            return text(
                "既存のブランチとタグを保ち、kakikake-v1 を作成します。確認のうえ --yes を指定するか、別のリポジトリを選んでください。",
                "Only the new kakikake-v1 branch will be added. Review the repository and pass --yes, or choose another repository.",
            );
        }
        Error::GitHubSyncExists => {
            return text(
                "以前の同期キーを使って kakikake setup join で参加するか、別のリポジトリを選んでください。",
                "Use kakikake setup join with the original sync key, or choose another repository.",
            );
        }
        Error::GitHubNoSync => {
            return text(
                "参加先を確認してください。新しい同期は kakikake setup init で開始します。",
                "Check the sync destination. To start a new sync, use kakikake setup init.",
            );
        }
        Error::GitHubPrivate => {
            return text(
                "非公開リポジトリを選び直してください。公開範囲は変更していません。",
                "Choose a private repository. Visibility has not been changed.",
            );
        }
        Error::GitHubMissing => {
            return text(
                "名前とアクセス権を確認してください。新規作成には setup init で --create-private-repo を指定します。",
                "Check the name and access. To create a private repository, use setup init with --create-private-repo.",
            );
        }
        Error::GitHubChanged => {
            return text(
                "kakikake setup から同期先を選び直してください。",
                "Run kakikake setup and select the repository again.",
            );
        }
        _ => {}
    }
    match step {
        "registration" => text(
            "kakikake setup の「設定を管理する」から「登録状況を確認する」を選んでください。",
            "Choose Manage settings, then Show registration status in kakikake setup.",
        ),
        "include_existing" => text(
            "取り込む場合は --include-existing を指定してください。",
            "Use --include-existing to import existing files.",
        ),
        "op_account" => text(
            "op account list を確認し、必要なら --op-account を指定してください。",
            "Check op account list and specify --op-account if needed.",
        ),
        "op_vault" => text(
            "自分用の保管庫を --op-vault-name または --op-vault で指定してください。",
            "Choose your own vault with --op-vault-name or --op-vault.",
        ),
        "verify_1password" => text(
            "1Password で保存を確認してください。未作成と確認できたときだけ --op-create を使います。",
            "Check 1Password. Use --op-create only after confirming the Document is absent.",
        ),
        "find_document" => text(
            "同期キーの Document を --op-document で指定してください。",
            "Specify the sync key with --op-document.",
        ),
        "github" => text(
            "通信環境と非公開リポジトリへのアクセス権を確認してから、もう一度実行してください。",
            "Check your connection and access to the private repository, then try again.",
        ),
        "reset" => text(
            "watch を停止し、--dry-run で確認した --vault-id と --yes を指定してください。",
            "Stop watch and pass --yes with the --vault-id from --dry-run.",
        ),
        "initial_sync" => text("Git の接続を確認してください。", "Check Git connectivity."),
        "watch" => text("自動記録の状態を確認してください。", "Check watch status."),
        _ => text(
            "kakikake setup --help で指定方法を確認してください。",
            "See kakikake setup --help for usage.",
        ),
    }
}
