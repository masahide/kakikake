# Setup and automation

English · [日本語](./setup-ja.md)

Run `kakikake setup` in a terminal. Use the arrow keys and Enter to select an option, Ctrl+U to clear a field and Esc to cancel.

1. Start a new sync, join from another device or record changes locally.
2. Choose a working folder and device name. Including existing notes makes them eligible for recording and upload on the first sync.
3. For GitHub, sign in to [GitHub CLI](https://cli.github.com/) and configure Git access. Choose or create an empty private repository dedicated to sync. When joining, choose the same repository. Enter the owner and repository name manually if you don't see it in the list.
4. Enable [1Password CLI integration](./1password.md) and choose a vault only you can read. For file-based keys, keep the key outside your working folder.
5. Choose whether to start watching, review the settings and confirm. Approve the 1Password prompt if requested.

To check status, resume setup or archive local history, select the corresponding action on the first screen and choose a registered folder from the list. Stop the watcher before archiving.

## AI agents and scripts

Create the sync on Windows and join on another device. Replace `OWNER/REPO` with your repository. Omit `--create-private-repo` for an existing repository. Add `--ssh` to use Git over SSH.

```powershell
kakikake setup init "$HOME/notes" --github OWNER/REPO --create-private-repo --1password --include-existing --watch --non-interactive --json
```

```sh
kakikake setup join "$HOME/notes" --github OWNER/REPO --1password --watch --non-interactive --json
```

Either `--non-interactive` or `--json` disables terminal prompts. 1Password may still ask you to authenticate. Use `--dry-run` to preview local imports and key storage before creating anything. Setup checks repository visibility when you apply the plan.

Setup selects a single account and defaults to a vault called `Private`. Specify `--op-account` and either `--op-vault-name` or `--op-vault` to resolve ambiguity. Join checks Kakikake Sync Documents in the vault against the remote. Specify `--op-document` for more than 32 candidates or multiple matches. WSL looks for op and then op.exe on PATH. Use `--op-exe` to specify an absolute path.

## Resume an interrupted setup

```sh
kakikake setup doctor --json
kakikake setup status "$HOME/notes" --json
kakikake setup resume "$HOME/notes" --non-interactive --json
```

Doctor checks for Git, GitHub authentication and access to the 1Password account list. Check the exit code and the JSON fields `status`, `step` and `next_action`. Resume checks the saved key against the local registration. If the create response was lost, setup can recover using the same Document. Only pass `--op-create` to `resume` after confirming the Document is absent. Resume remembers the original `--watch` request.

## Archive a test registration

Stop the watcher and confirm the Vault ID before archiving.

```sh
kakikake --vault "$HOME/notes" watch stop
kakikake setup reset "$HOME/notes" --dry-run --json
kakikake setup reset "$HOME/notes" --vault-id VAULT_ID --yes --non-interactive --json
```

Reset moves the registration, local history and device keys to the directory shown in `archive` under the private data directory. It preserves working files, external key files, GitHub repositories and 1Password items.
