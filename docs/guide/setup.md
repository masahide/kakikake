# Setup and automation

English · [日本語](./setup-ja.md)

Run `kakikake setup` in a terminal. Use the arrow keys and Enter to select an option, Ctrl+U to clear a field and Esc to cancel.

1. Choose **Sync with GitHub**, **Record locally** or **Manage settings**.
2. Choose a working folder and device name. If this device already knows the folder, you can check its status or resume setup.
3. For GitHub, sign in to [GitHub CLI](https://cli.github.com/) and configure Git access. Pick a private repository or enter a new name. If the repository is missing from the list, enter the owner and repository name or a URL.
4. Review the repository and the proposed action. Choose a [1Password vault](./1password.md) or a key file outside your working folder. For an existing sync, use the key saved on the first device.
5. Choose whether to start watching, review the settings and confirm. Including existing notes makes them eligible for recording and upload on the first sync.

**Manage settings** lets you check registration, resume setup, diagnose connections or archive local history. Stop the watcher before archiving.

## What happens when you choose a repository

Choose **Sync with GitHub** on every device. Before asking for a 1Password vault, setup checks the repository and suggests an action. You can also choose another repository.

| Repository state | Next step |
| --- | --- |
| Name not found | Check the name and your access. If you choose to create the repository, setup makes it private after final confirmation. |
| Empty or only one empty initial commit | Start syncing. An existing `main` branch stays intact. |
| Files such as a README or other history | Review collaborators and Actions settings. If you continue, setup adds only the `kakikake-v1` sync branch. Existing files, branches and tags stay intact. |
| A `kakikake-v1` branch exists | Join after verifying the original sync key. To start a separate sync, choose another repository. |

Public, internal and archived repositories are ineligible. After reinstalling, you can rejoin an existing sync with the original key. Choose an empty working folder to keep your local notes separate.

## AI agents and scripts

Create the sync on Windows and join on another device. Replace `OWNER/REPO` with your repository. Omit `--create-private-repo` for an existing repository. Add `--ssh` to use Git over SSH.

```powershell
kakikake setup init "$HOME/notes" --github OWNER/REPO --create-private-repo --1password --include-existing --watch --non-interactive --json
```

```sh
kakikake setup join "$HOME/notes" --github OWNER/REPO --1password --watch --non-interactive --json
```

Either `--non-interactive` or `--json` disables terminal prompts. 1Password may still ask you to authenticate. Use `--dry-run` with `setup init` or `setup join` to preview local imports and key storage. Setup checks GitHub when you apply the plan.

`init` and `join` each perform only the requested operation. For repositories with files or history, unattended `init` stops with `confirmation_required` (exit 5). Review the repository and pass `--yes` to continue. A single empty initial commit needs no extra approval. Even with `--yes`, setup preserves existing syncs. If `step` is `github`, check `error.reason` and `next_action.hint`.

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
