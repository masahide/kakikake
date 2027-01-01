use super::*;

// A title is only a candidate. Require the recovery record's ID and the authenticated
// remote catalog to agree before choosing a Document. register verifies again on join.
pub(super) fn discover_join(options: &mut op::Options, remote: &Remote) -> Result<()> {
    let docs = options.sync_documents()?;
    if docs.is_empty() || docs.len() > 32 {
        return Err(Error::NeedInput);
    }
    let home = ledger::home()?;
    let mut found = None;
    for (document, expected) in docs {
        options.op_document = Some(document.clone());
        let (vault, key) = match options.load() {
            Ok(value) => value,
            Err(Error::Corrupt) => continue,
            Err(err) => return Err(err),
        };
        if vault != expected {
            continue;
        }
        match sync::verify_join(&home, remote, &vault, &key) {
            Ok(()) if found.is_none() => found = Some(document),
            Ok(()) => return Err(Error::NeedInput),
            Err(Error::Corrupt) => continue,
            Err(err) => return Err(err),
        }
    }
    options.op_document = Some(found.ok_or(Error::NeedInput)?);
    Ok(())
}

pub(super) fn status(root: &Path) -> Result<Value> {
    let dir = ledger::directory(root)?;
    let state = ledger::registered_state(&dir)?;
    if state.root_id != fs::root_identity(root)? {
        return Err(Error::InvalidRoot);
    }
    let watching = watch::running(&dir)?;
    let pending = state.initializing.is_some();
    let watch_requested = state.setup.as_ref().is_some_and(|i| i.watch);
    let step = if state
        .op_registration
        .as_ref()
        .is_some_and(|r| r.document.is_none())
    {
        "verify_1password"
    } else if pending {
        "initial_sync"
    } else if watch_requested && !watching {
        "watch"
    } else {
        "complete"
    };
    let mut data = json!({
        "status": if pending { "interrupted" } else { "ready" },
        "step":step, "vault_id":state.vault, "vault_root":safe(&state.root),
        "device":safe(state.device_name()), "watching":watching,
        "backend":state.settings.remote.as_ref().map_or("local",Remote::kind),
        "recorded":state.versions.len(), "last_sync_success": state.sync.last_success
    });
    if let Some(Remote::Git(url)) = &state.settings.remote
        && let Ok(repo) = hosts::Repository::from_clone_url(url)
    {
        data["github_url"] = json!(repo.web_url());
        data["git_protocol"] = json!(repo.protocol());
    }
    if let Some(intent) = state.setup {
        data["operation"] = json!(if intent.join { "join" } else { "init" });
        if intent.git_only {
            data["git_only"] = json!(true);
        }
    }
    if step == "verify_1password" {
        data["op_title"] = json!(format!("Kakikake Sync {}", state.vault));
    }
    if step != "complete" {
        data["next_action"] = json!({"command":"setup resume","requires_user":false});
    }
    Ok(data)
}

impl Session {
    pub(super) fn resume(
        &mut self,
        root: &Path,
        watch: bool,
        exe: Option<PathBuf>,
        document: Option<String>,
        create: bool,
    ) -> Result<Value> {
        let dir = ledger::directory(root)?;
        let state = ledger::registered_state(&dir)?;
        if state.root_id != fs::root_identity(root)? {
            return Err(Error::InvalidRoot);
        }
        if self.dry {
            return status(root);
        }
        self.resume = true;
        if state.initializing.is_some()
            && state.setup.as_ref().is_some_and(|intent| !intent.git_only)
            && let Some(Remote::Git(url)) = &state.settings.remote
            && !Path::new(url).is_absolute()
        {
            self.step = "github";
            self.progress(
                "GitHub の同期先を再確認しています…",
                "Rechecking the GitHub repository…",
            );
            let repo = hosts::Repository::from_clone_url(url)?;
            self.repository = Some(repo.clone());
            github::recheck(&repo)?;
        }
        let watch = watch || state.setup.as_ref().is_some_and(|intent| intent.watch);
        let mut retry = one_password::Retry {
            op_exe: None,
            op_document: None,
            op_create: false,
        };
        if let Some(scope) = state
            .op_registration
            .as_ref()
            .filter(|s| s.document.is_none())
        {
            self.step = "verify_1password";
            self.progress(
                "1Password に保存済みの同期キーを確認しています…",
                "Checking the saved sync key in 1Password…",
            );
            let options = scope.options(exe.clone());
            retry.op_exe = exe;
            if let Some(doc) = document {
                retry.op_document = Some(doc);
            } else if let Some(doc) = options.find_sync_document(&state.vault)? {
                retry.op_document = Some(doc);
            } else if create || (self.interactive && tui::recreate(&state.vault)?) {
                retry.op_create = true;
            } else {
                return Err(Error::OpUncertain);
            }
        } else if document.is_some() || create {
            return Err(Error::Invalid);
        }
        if state.initializing.is_some() {
            self.step = "initial_sync";
            self.progress(
                "中断した初回同期を再開しています…",
                "Resuming the initial sync…",
            );
            let out = one_password::retry(Some(root), retry, true)?;
            return self.finish(root, out, watch);
        }
        self.start_watch(root, watch)?;
        status(root)
    }

    fn start_watch(&mut self, root: &Path, requested: bool) -> Result<()> {
        if requested && !watch::running(&ledger::directory(root)?)? {
            self.step = "watch";
            self.progress("自動記録を開始しています…", "Starting automatic recording…");
            watch::run(root, watch::Watch::start(), true)?;
        }
        Ok(())
    }

    pub(super) fn finish(&mut self, root: &Path, output: Output, watch: bool) -> Result<Value> {
        let result: Value = serde_json::from_str(&output.stdout)?;
        if output.code != 0 {
            return Err(Error::NotReady);
        }
        self.start_watch(root, watch)?;
        let mut data = status(root)?;
        for name in [
            "op_account",
            "op_vault",
            "op_document",
            "op_note_saved",
            "join_command",
        ] {
            if let Some(value) = result.get(name) {
                data[name] = value.clone();
            }
        }
        Ok(data)
    }

    pub(super) fn reset(&mut self, folder: &Path, expected: Option<String>) -> Result<Value> {
        self.step = "reset";
        let root = ledger::select(Some(folder))?;
        let dir = ledger::directory(&root)?;
        let mut data = status(&root)?;
        if self.dry {
            data["status"] = json!("planned");
            data["operation"] = json!("reset");
            return Ok(data);
        }
        let id = data["vault_id"].as_str().ok_or(Error::Corrupt)?;
        if expected.as_deref().is_some_and(|s| s != id) {
            return Err(Error::Stale);
        }
        if (!self.yes || expected.is_none()) && (!self.interactive || !tui::reset(&data)?) {
            return Err(Error::Confirm);
        }
        // Archive on the same volume under the protected ledger root. Never follow
        // working paths, remove keys or alter GitHub/1Password during a local reset.
        let _setup = setup_lock()?;
        let base = ledger::home()?;
        let _registry = ledger::lease(&base, "registry.lock", Duration::ZERO)?;
        let _control = ledger::lease(&dir, "control.lock", Duration::ZERO)?;
        let _owner = ledger::lease(&dir, "owner.lock", Duration::ZERO)?;
        let _sync = ledger::lease(&dir, "sync.lock", Duration::ZERO)?;
        let v = Vault::open_history(&root)?;
        if v.state.vault != id {
            return Err(Error::Stale);
        }
        let archive = base.join(format!("reset-{id}-{}", super::id()?));
        // Windows refuses to rename a directory containing open handles, including
        // our own locks. Keep setup and registry locked against re-registration.
        #[cfg(windows)]
        drop((v, _control, _owner, _sync));
        #[cfg(not(windows))]
        v.close_database_and_rename(&archive)?;
        #[cfg(windows)]
        std::fs::rename(&dir, &archive)?;
        Ok(json!({"status":"archived","vault_id":id,"archive":safe(&archive.to_string_lossy())}))
    }
}
