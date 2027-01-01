# Setup and automation

English · [日本語](./setup-ja.md)

Run `kakikake setup` in a terminal. Use the arrow keys and Enter to select an option. Scroll up to review earlier questions and answers. Press Esc to cancel.

1. Choose **Sync with GitHub**, **Record locally** or **Manage settings**.
2. Choose **the folder containing the files you want to record**. Press Enter to use the folder where you ran the command or Ctrl+U to clear the field and enter a different path. When joining an existing sync, this folder receives files on this device. The device name identifies changes in your history.
3. For GitHub, sign in to [GitHub CLI](https://cli.github.com/) and configure Git access. If you are signed in to multiple servers, choose one first. Select a private repository or enter a new name or URL.
4. Review the repository and the proposed action. Choose a [1Password vault](./1password.md) or a key file outside your working folder. For an existing sync, use the key saved on the first device.
5. Choose whether to start watching, review the settings and confirm. Including existing notes makes them eligible for recording and upload on the first sync.

If you select a registered folder, you can check its status or resume setup. **Manage settings** also lets you diagnose connections or archive local history. Stop the watcher before archiving.

## Choose a GitHub server

[Install Git and GitHub CLI](../../README.md#requirements-on-each-device) on the first device and on each joining device. Setup uses `gh` to verify the private repository and sync branch. Transfers use `git`. Sign in to GitHub CLI for setup even if Git already connects successfully.

Run these checks for GitHub.com. For GitHub Enterprise Server, replace `github.com` with your hostname.

```sh
git --version
gh --version
gh auth status --hostname github.com
```

Check the [sign-in status](https://cli.github.com/manual/gh_auth_status). If you are signed out, run the following command.

```sh
gh auth login --hostname github.com
```

After signing in, repeat `kakikake setup` or the `setup join` command from 1Password. Use `setup resume` only if registration already started.

The **GitHub** field shows the repository’s web page. Choose the repository once. Kakikake uses Git on this device for transfers without asking you to select HTTPS or SSH.

For a list selection, repository name or web page URL, setup builds the clone URL using the server’s [GitHub CLI `git_protocol` setting](https://cli.github.com/manual/gh_config). The default is HTTPS. Git applies [this device’s URL rewrites and authentication settings](./notes.md#sync-destinations).

To specify a clone URL, enter `git@ghe.example.com:OWNER/REPO.git` or `https://ghe.example.com/OWNER/REPO.git`. Use a hostname without a custom port or path. Keep passwords and tokens out of the URL.

`--github work.github.com/OWNER/REPO` and `--github git@work.github.com:OWNER/REPO.git` also work when `~/.ssh/config` maps `Host work.github.com` to `HostName github.com`. Git uses the SSH alias to select the key. GitHub CLI looks up the repository on the server named by `HostName`.

If your active GitHub CLI account cannot access an existing sync, verify that its repository is private and add `--git-only --private` to `setup join`. Kakikake skips the GitHub CLI checks and uses the original sync key to verify the sync branch fetched by Git. When using a command from a 1Password note, replace its `--github` value with the SSH clone URL on this device and keep the vault and Document arguments.

```sh
kakikake setup join "$HOME/notes" --github git@work.github.com:OWNER/REPO.git --git-only --private --1password
```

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

Create the sync on Windows and join on another device. Replace `github.com` and `OWNER/REPO` with your server and repository. Omit `--create-private-repo` for an existing repository. The optional `--ssh` flag passes an SSH URL to Git.

```powershell
kakikake setup init "$HOME\notes" --github https://github.com/OWNER/REPO --create-private-repo --1password --include-existing --watch --non-interactive --json
```

```sh
kakikake setup join "$HOME/notes" --github https://github.com/OWNER/REPO --1password --watch --non-interactive --json
```

You can also pass `--github HOST/OWNER/REPO`. The short argument `--github OWNER/REPO` refers to GitHub.com. In the wizard, a short name uses the selected server. In JSON, `github_url` is the web page and `git_protocol` describes the clone URL before Git applies any rewrites. The doctor command lists signed-in servers in `github_hosts`.

Either `--non-interactive` or `--json` disables terminal prompts. 1Password may still ask you to authenticate. Use `--dry-run` with `setup init` or `setup join` to preview local imports and key storage. Setup checks GitHub when you apply the plan.

`init` and `join` each perform only the requested operation. For repositories with files or history, unattended `init` stops with `confirmation_required` (exit 5). Review the repository and pass `--yes` to continue. A single empty initial commit needs no extra approval. Even with `--yes`, setup preserves existing syncs. If `step` is `github`, check `error.reason` and `next_action.hint`.

Setup selects a single account and defaults to a vault called `Private`. Specify `--op-account` and either `--op-vault-name` or `--op-vault` to resolve ambiguity. Join checks Kakikake Sync Documents in the vault against the remote. Specify `--op-document` for more than 32 candidates or multiple matches. WSL looks for op and then op.exe on PATH. Use `--op-exe` to specify an absolute path.

## Resume an interrupted setup

```sh
kakikake setup doctor --json
kakikake setup status "$HOME/notes" --json
kakikake setup resume "$HOME/notes" --non-interactive --json
```

If `step` is `github`, check `error.reason` and `next_action.hint` before changing any registration or key.

| `error.reason` | What to do |
| --- | --- |
| `github_cli_missing` | Install GitHub CLI and check `gh --version` in the same terminal. |
| `github_host_login_required` | Run the displayed `gh auth login --hostname …` command for your server. |
| `github_auth_status_unavailable` | Check your connection, then run `gh auth status` and `gh --version` to check sign-in and the GitHub CLI version. |
| `github_repository_unavailable` | Check your connection and repository permissions. |

If authentication fails during the first sync, run the displayed `git ls-remote` command to check read access to the same repository. The first push also needs write access. After fixing your Git settings, run `setup resume` to continue with the saved URL and sync key.

`kakikake setup doctor` checks for `git` and `gh`, GitHub sign-in and access to the 1Password account list. In JSON, `github_cli` indicates whether `gh` was found, `github` indicates a verified login and `github_hosts` lists signed-in servers. Check the exit code and the JSON fields `status`, `step` and `next_action`. Resume checks the saved key against the local registration. If the create response was lost, setup can recover using the same Document. Only pass `--op-create` to `resume` after confirming the Document is absent. Resume remembers the original `--watch` request.

## Archive a test registration

Stop the watcher and confirm the Vault ID before archiving.

```sh
kakikake --vault "$HOME/notes" watch stop
kakikake setup reset "$HOME/notes" --dry-run --json
kakikake setup reset "$HOME/notes" --vault-id VAULT_ID --yes --non-interactive --json
```

Reset moves the registration, local history and device keys to the directory shown in `archive` under the private data directory. It preserves working files, external key files, GitHub repositories and 1Password items.
