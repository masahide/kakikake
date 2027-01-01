# Windows interruption and recovery tests

English · [日本語](./README-ja.md)

Use local NTFS on Windows, the Rust toolchain specified by the repository and MSVC. Run `cargo fetch --locked` first so the application can build offline. Keep test executables and working data out of version control.

## Run the probe

Start PowerShell at the root of a trusted checkout. Use a dedicated local test directory. Avoid network drives and reparse points.

```powershell
cargo build --locked --manifest-path devtools/Cargo.toml
$tool = ".\devtools\target\debug\kakikake-devtools.exe"
$work = (New-Item -ItemType Directory -Force -Path .\target\recovery).FullName
$probe = @("windows-recovery", "--source", ".", "--work", $work)
& $tool @probe --check
& $tool @probe --run
```

For a submitted source snapshot, set `--source` to its absolute path, `--sha256` to the expected SHA-256 of its `files.sha256` and `--work` to a directory outside the snapshot. Each manifest line has a lowercase hexadecimal SHA-256, two spaces and a relative path using `/`. For a working tree, omit `--sha256`. The probe checks that build inputs match before and after the run.

- `--check` reads the inputs and runs checks in memory. It verifies the manifest and individual hashes for submitted snapshots. In every mode it checks that each stop site is unique and verifies expectations for 98 cases. Review the stop sites if their context changes. The probe skips `tests/`.
- `--run` performs the same checks and creates a new `trial-*/` under `--work`. It copies only Rust files under `src/`, `src/live/help.txt`, `src/live/help-ja.txt`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` and `docs/design/rust-design.md`. It rejects reparse points, hard-linked source files and version mismatches. It builds with `cargo build --offline --locked --release`.
- `stop.exe` adds only the stop marker and reserved ID reporting. A separate copy produces `observer.exe` for `status`. This build alone adds observation functions and changes module visibility to read the history database, check SQLite integrity and call `sync::transfer::eligible`. The recovery probe uses no transfers, automatic recording, network, Git or external authentication.
- Every `cases-*/<case>/` gets separate, empty `vault` and `home` directories and a `probe` workspace. Child processes receive a restricted environment, an absolute `KAKIKAKE_HOME` for that case and arguments limited to that vault. Only short synthetic texts are used. Summaries omit standard input and output, contents, keys and actual IDs.
- The probe rechecks source hashes after the run. Inspect `inputs.sha256`, `stop.sha256`, `observer.sha256` and `cases-*/results.jsonl` in the trial directory. Results have one line per case. Exit code 0 means all expectations matched. Use a fresh directory each time and limit cleanup to directories created by that run.

## Stop sites

The parent starts the test CLI directly with `std::process::Command`, without a shell. After the child writes the expected marker and waits, the parent calls `Child::kill` on that child's handle, invoking `TerminateProcess` on Windows. Normal exit, timeout, a mismatched marker or a response at the stop point fails the case. The marker lives in a sibling of `vault` to avoid interfering with directory handles held by Kakikake.

| Marker | Stop point | Expected result with no further changes |
| --- | --- | --- |
| `prepared` | Planned ID, content and operation committed to the history database | `scan` leaves the file alone. Replaying the request uses the planned ID. |
| `writing` | Exclusive access, checks, file identity and initial state confirmed | Hold even if writing has yet to begin. |
| `partial` | First half of the write completed on the same handle | Preserve the partial contents and hold. |
| `flushed` | Flush and full readback completed, before final commit | Finalize only the planned ID. |
| `db_in_progress` | Final SQL executed, before transaction commit | Durable state remains `writing`. Finalize only the planned ID. |
| `done` | Completion committed, before the first response | Return the reserved ID on replay. |
| `stage` | Empty temporary file created exclusively, before saving its identity | No final name. State stays `prepared`. Explicit replay starts with a new temporary file. |
| `saved` | Temporary file identity saved, before publication | No final name. Keep `prepared` and the identity. Hold on recovery. |
| `published` | Immediately after `publish_new` succeeds | Empty file at the final name. Keep `prepared` and the identity. Hold on recovery. |
| `created` | Root rechecked after creation, before pre-write checks | Same as `published`. Also used in rename and lock tests. |

## Checks

1. Run `vault init <empty-root> --device A --json` and check for local-only mode, zero records and no watcher. For appends, create the original version with `add --new memo.md --stdin --request-id base-q0`. Interrupt `--vault <root> add --new memo.md` or `--vault <root> add --to <original-version-id>` with `--stdin --request-id recovery-q1 --json`.
2. Six original stop sites, two operations and two recovery paths give 24 cases. The scan-first path also checks `status` before recovery. The replay-first path runs no other CLI command between interruption and replay. Before and after each command, check existence, full contents, volume and file numbers, and creation and modification times. Allow writes only for creation and explicit resumption.
3. Another 20 cases cover external edits, restoring the original bytes on the same file, disappearance, replacement with identical name and bytes, saves after losing a response, a newly occupied destination and the `created` boundary. Restore the original modification time where possible. A changed append source at `prepared` yields `stale_ref`. An occupied new-file destination yields `blocked` even when bytes match.
4. Replay each request twice. For completion, compare the reserved ID, `replayed=true` and `local_only`. Expect exit 1 and `io_error` for a hold, exit 6 and `stale_ref` for cancellation, and exit 6 and `request_id_reused` for changed input under the same request ID. Repeat `scan` and compare `status`, `status --path memo.md`, `log`, `show` and the database.
5. For holds, check `write_in_doubt`, the hold ID, unavailable verification, absence of transfer information, and absence of the planned version from history and transfer candidates. Check prior, planned and observed contents separately. Compare hashes after decrypting the separately stored observation when readable. A missing file has no observation. Later edits after completion keep their own version across replays.

For replacement with identical contents after append preparation or completion, compare default handling with `replacement hold --path memo.md`. The default avoids duplicate versions. The hold policy requires review. Check `write_in_doubt` separately for identity changes during a write.

## Recovery under locks

Twelve cases cover an empty file after interrupted creation, a file placed by another app before creation, and a flushed append. Each case combines scan-first or replay-first recovery with one of two handles.

- `busy` keeps a read-write handle open in the parent, incompatible with Kakikake's `FILE_SHARE_READ`.
- `exclusive` opens with `CreateFileW` and no sharing. In both variants the parent checks all bytes and the identity through that handle before and after each command and never writes through it.

An unreadable new file becomes `blocked`. Replay returns exit 1 and `io_error`. Unreadable contents remain unobserved. Releasing the lock, replaying or repeating `scan` must leave the hold in place and the file outside history and transfer candidates. The append control stays in `writing` under lock, then rechecks identity and all bytes before finalizing the planned version.

## Renames and scope changes

In 12 rename cases the parent renames `memo.md` to `moved.md` within the same vault after terminating the child. Check identity, timestamps and all bytes before and after. Incomplete files must stay out of history and transfer candidates.

- Compare immediate renames with renames after a readable hold for `created`, `writing` and `partial` on creation and `writing` and `partial` on append.
- Also test a hold under an external exclusive lock at `created` and a replacement candidate after completing an append with `replacement hold`.
- Record scan counts, `log`, database identities, transfer eligibility under the new name and state after two replays in `details` in `results.jsonl`.
- In the 16 incomplete rename cases across the suite, preview `sync resolve` with `--cancel`, confirm with the preview ID and rescan. The renamed file must appear exactly once as a local version and stay ineligible for transfer.

Eight scope cases preview and confirm `vault scope --exclude memo.md` followed by `--include memo.md` at four stop sites each for creation and append. The generation advances twice while the request retains its original generation. Stale plans cancel before writing and go on hold during writing. Finalized unsent versions stay private when scope is restored.

## Additional creation cases

Twenty more cases check publication and file identity.

- Stop at `stage`, `saved` and `published` and compare scan-first and replay-first recovery. Before publication, expect exactly one empty `.kakikake-<32 lowercase hex digits>.tmp` in the same directory. Leftover temporary files stay untouched and outside history and transfers. Only the final name exists after publication.
- Test deletion after `published` on both paths and check that the file stays absent. Five rename cases cover immediate rename, rename after a hold, a hold under exclusive lock, creation after deleting a prior file of the same name and a hold after recreating the file with a new identity.
- Four cases recreate a different file at the same path immediately after deletion during creation or append. Three cases create a new file after deleting an earlier one. Distinguish file numbers even when NTFS preserves creation time. Compare any database identity with the hash of the measured Windows volume and file numbers.
- Use `--case` to repeat individual cases. This example runs two rename reproductions, one control and two cases immediately after publication.

```powershell
& $tool @probe --run --case new-created-immediate-move --case new-created-locked-move --case new-created-held-move --case new-published-immediate-move --case new-published-locked-move
```

These tests cover forced process termination. Power loss, disk failure, actual remote transfers and races with background processes are outside their scope. Transfer eligibility refers to the local candidate check only.

## Output interruptions

[The output interruption test](../src/windows/recovery/output.rs) checks 100 cases at 28 stop sites during export, backup, restore, and rescue, release or disposal of quarantined edits. Checks cover partial files, incomplete markers, uncommitted keys, retries at the same destination and preservation of original records. Each case uses its own local Git remote.

```powershell
cargo run --locked --manifest-path devtools/Cargo.toml -- output-interruption --check
cargo run --locked --manifest-path devtools/Cargo.toml -- output-interruption --run
```

`--check` validates the stop sites. `--run` creates a fresh workspace under `target/output-checks/` and builds separate normal and interruptible executables.
