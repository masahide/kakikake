//! Only the explicit wizard and interactive choices own the terminal. No key material
//! passes through these widgets. Restore cooked mode before running external tools.
use super::*;
use crossterm::{
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind,
        KeyModifiers,
    },
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Layout},
    style::{Color, Style, Stylize},
    widgets::{Block, List, ListState, Paragraph, Wrap},
};
use std::io;

struct Restore;
impl Drop for Restore {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            DisableBracketedPaste,
            LeaveAlternateScreen,
            crossterm::cursor::Show
        );
        let _ = terminal::disable_raw_mode();
    }
}

fn prompt(title: &str, choices: &[String], input: &mut String) -> Result<usize> {
    terminal::enable_raw_mode()?;
    let _guard = Restore;
    execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut selection = ListState::default().with_selected(Some(0));
    let editing = choices.is_empty();
    let help = if editing {
        text(
            "入力  Ctrl+U クリア  Enter 決定  Esc 中止",
            "Type a value  Ctrl+U clear  Enter accept  Esc cancel",
        )
    } else {
        text(
            "↑↓ 選択  Enter 決定  Esc 中止",
            "↑↓ select  Enter accept  Esc cancel",
        )
    };
    loop {
        terminal.draw(|frame| {
            let block = Block::bordered()
                .title(" Kakikake · setup ")
                .border_style(Style::new().cyan());
            let inner = block.inner(frame.area());
            frame.render_widget(block, frame.area());
            let question = Paragraph::new(title).wrap(Wrap { trim: false }).bold();
            let height = question
                .line_count(inner.width)
                .min(usize::from(inner.height.saturating_sub(4))) as u16;
            let [top, middle, bottom] = Layout::vertical([
                Constraint::Length(height + 1),
                Constraint::Min(1),
                Constraint::Length(2),
            ])
            .areas(inner);
            frame.render_widget(question, top);
            if editing {
                frame.render_widget(
                    Paragraph::new(format!("❯ {}▏", safe(input)))
                        .cyan()
                        .wrap(Wrap { trim: false }),
                    middle,
                );
            } else {
                let list = List::new(choices.iter().map(|s| safe(s)))
                    .highlight_symbol("❯ ")
                    .highlight_style(Style::new().fg(Color::Black).bg(Color::Cyan).bold());
                frame.render_stateful_widget(list, middle, &mut selection);
            }
            frame.render_widget(Paragraph::new(help).wrap(Wrap { trim: false }), bottom);
        })?;
        let key = match event::read()? {
            Event::Paste(value) if editing => {
                input.extend(value.chars().filter(|c| !c.is_control()));
                continue;
            }
            Event::Key(key) if key.kind != KeyEventKind::Release => key,
            _ => continue,
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let index = selection.selected().unwrap_or_default();
        match key.code {
            KeyCode::Esc => return Err(Error::Confirm),
            KeyCode::Char('c') if ctrl => return Err(Error::Confirm),
            KeyCode::Enter if !editing || !input.trim().is_empty() => return Ok(index),
            KeyCode::Down if !editing => selection.select(Some((index + 1) % choices.len())),
            KeyCode::Up if !editing => {
                selection.select(Some((index + choices.len() - 1) % choices.len()))
            }
            KeyCode::Backspace if editing => {
                input.pop();
            }
            KeyCode::Char('u') if editing && ctrl => input.clear(),
            KeyCode::Char(c) if editing && !ctrl && !c.is_control() => input.push(c),
            _ => (),
        }
    }
}

pub(super) fn choose(title: &str, rows: &[String]) -> Result<usize> {
    if rows.is_empty() {
        return Err(Error::NeedInput);
    }
    prompt(title, rows, &mut String::new())
}

fn input(title: &str, default: &str) -> Result<String> {
    let mut value = default.to_owned();
    prompt(title, &[], &mut value)?;
    Ok(value.trim().to_owned())
}

fn yes(title: &str) -> Result<bool> {
    Ok(choose(
        title,
        &[text("はい", "Yes").into(), text("いいえ", "No").into()],
    )? == 0)
}

pub(super) fn include(count: usize) -> Result<bool> {
    yes(&format!(
        "{}  {count}",
        text(
            "既存ファイルを取り込みますか？  対象件数",
            "Include existing files?  Count"
        )
    ))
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
    yes(&format!(
        "{}\n{}",
        report(summary),
        text("この内容で開始しますか？", "Start with these settings?")
    ))
}

fn repository(plan: &mut Plan, join: bool) -> Result<()> {
    let mut choices = vec![
        text("非公開リポジトリを選択", "Pick a private repository").into(),
        text(
            "所有者名/リポジトリ名 または URL を入力",
            "Enter owner/repo or URL",
        )
        .into(),
    ];
    if !join {
        choices.push(text("非公開リポジトリを作成", "Create a private repository").into());
    }
    let name = match choose("GitHub", &choices)? {
        0 => {
            let mut names = github::repositories(join)?;
            names.push(text("手入力…", "Enter manually…").into());
            let i = choose("GitHub", &names)?;
            if i + 1 == names.len() {
                input("GitHub   owner/repo", "")?
            } else {
                names.swap_remove(i)
            }
        }
        1 => input("GitHub   owner/repo", "")?,
        _ => {
            plan.create_private_repo = true;
            let user = github::login()?;
            let folder = plan
                .folder
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("notes");
            input("GitHub   owner/repo", &format!("{user}/kakikake-{folder}"))?
        }
    };
    plan.github = Some(name);
    Ok(())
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
    let i = choose(text("登録済みのフォルダ", "Registered folders"), &roots)?;
    Ok(roots.swap_remove(i).into())
}

pub(super) fn wizard() -> Result<Action> {
    let mode = choose(
        text("どのように使いますか？", "How will you use Kakikake?"),
        &[
            text("新しく同期を始める", "Start a new sync").into(),
            text("別の端末から参加する", "Join an existing sync").into(),
            text("この端末だけで記録する", "Record locally").into(),
            text("中断した設定を再開する", "Resume setup").into(),
            text("接続を診断する", "Check connections").into(),
            text("登録状況を確認する", "Show registration status").into(),
            text(
                "この端末の登録と履歴を退避する",
                "Archive local registration and history",
            )
            .into(),
        ],
    )?;
    if mode == 4 {
        return Ok(Action::Doctor { op_exe: None });
    }
    if mode >= 3 {
        let folder = registered_folder()?;
        return Ok(match mode {
            5 => Action::Status { folder },
            6 => Action::Reset {
                folder,
                vault_id: None,
            },
            _ => Action::Resume {
                folder,
                watch: false,
                op_exe: None,
                op_document: None,
                op_create: false,
            },
        });
    }
    let folder = PathBuf::from(input(
        text("作業フォルダ", "Working folder"),
        &env::current_dir()?.to_string_lossy(),
    )?);
    let mut plan = Plan {
        folder,
        device: Some(input(text("端末名", "Device name"), platform())?),
        ..Default::default()
    };
    if mode < 2 {
        repository(&mut plan, mode == 1)?;
        plan.one_password = choose(
            text("同期キー", "Sync key"),
            &["1Password".into(), text("キーファイル", "Key file").into()],
        )? == 0;
        if !plan.one_password {
            let question = if mode == 1 {
                text("同期キーのファイル", "Existing sync key file")
            } else {
                text("新しい同期キーの保存先", "New sync key file")
            };
            plan.key_file = Some(input(question, "")?.into());
        }
    }
    plan.watch = yes(text(
        "自動記録と同期を開始しますか？",
        "Start automatic recording and sync?",
    ))?;
    Ok(if mode == 1 {
        Action::Join(plan)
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
        ("github", "GitHub", "GitHub"),
        (
            "create_private_repo",
            "非公開リポジトリ作成",
            "Create private repository",
        ),
        ("git", "Git", "Git"),
        ("existing_files", "既存ファイル", "Existing files"),
        ("one_password", "1Password", "1Password"),
        ("op_account", "アカウント", "Account"),
        ("op_vault", "保管庫", "1Password vault"),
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
        let value = match &data[field] {
            Value::Null => continue,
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

pub(super) fn hint(step: &str) -> &'static str {
    match step {
        "registration" => text(
            "登録済みのフォルダは kakikake setup の「登録状況を確認する」から選べます。",
            "Choose Show registration status in kakikake setup to select a registered folder.",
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
            "gh auth status と非公開リポジトリを確認してください。",
            "Check gh auth status and the private repository.",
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
