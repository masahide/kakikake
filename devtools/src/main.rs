mod cli;
mod endurance;
mod files;
mod gcs;
#[cfg(test)]
mod guide_tests;
mod http;
mod install;
mod packs;
mod release;
#[cfg(windows)]
mod windows;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(about = "Build Kakikake, package and verify releases, and run isolated CLI tests")]
struct Args {
    #[command(subcommand)]
    command: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Build and test one native release input.
    BuildRelease { target: String },
    /// Assemble and verify six release assets without publishing.
    PackageRelease {
        #[arg(long, default_value_os_t = root().join("target/release-builds"))]
        inputs: PathBuf,
        #[arg(long, default_value_os_t = root().join("target/dist"))]
        output: PathBuf,
    },
    /// Check a downloaded distribution against an independent manifest digest.
    Verify(release::Distribution),
    /// Exercise the generated installer and offline removal in an isolated home.
    #[command(alias = "unix-install")]
    TestInstall(install::Options),
    /// Exercise sync against a disposable fake-gcs-server.
    LiveGcs(gcs::Options),
    /// Test recovery after quota and publication failures.
    LiveGcsRecovery(gcs::Options),
    /// Measure pack publication and restore against throwaway Git or HTTP storage.
    LivePacks(packs::Options),
    /// Measure two-device watcher stop, idle, restart, and catch-up.
    LiveEndurance(endurance::Options),
    /// Run the Windows guides under CP932 and UTF-8.
    #[cfg(windows)]
    WindowsManual(windows::Archive),
    /// Measure Windows sharing violations with and without a watcher.
    #[cfg(windows)]
    WindowsSaveContention(windows::Contention),
    /// Check single-attempt saves, replacements, and manual holds.
    #[cfg(windows)]
    WindowsEditor(windows::Editor),
    /// Validate or exercise the 98 ledger and working-copy interruption cases.
    #[cfg(windows)]
    WindowsRecovery(windows::recovery::Recovery),
    /// Validate or exercise 100 export, backup, restore and quarantine interruptions.
    #[cfg(windows)]
    OutputInterruption(windows::recovery::Inputs),
    /// Exercise pack interruption, contention, maintenance, and retry behavior.
    LivePacksRecovery { executable: PathBuf },
    #[command(hide = true)]
    ReceivePack { path: PathBuf },
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn main() -> Result<()> {
    match Args::parse().command {
        Task::BuildRelease { target } => release::build(&target),
        Task::PackageRelease { inputs, output } => release::package(&inputs, &output),
        Task::Verify(dist) => dist.verify(),
        Task::TestInstall(opts) => opts.run(),
        Task::LiveGcs(opts) => gcs::run(opts, false),
        Task::LiveGcsRecovery(opts) => gcs::run(opts, true),
        Task::LivePacks(opts) => packs::run(opts),
        Task::LiveEndurance(opts) => endurance::run(opts),
        #[cfg(windows)]
        Task::WindowsManual(zip) => windows::manual(zip),
        #[cfg(windows)]
        Task::WindowsSaveContention(opts) => opts.run(),
        #[cfg(windows)]
        Task::WindowsEditor(opts) => opts.run(),
        #[cfg(windows)]
        Task::WindowsRecovery(opts) => opts.execute(),
        #[cfg(windows)]
        Task::OutputInterruption(opts) => opts.output(),
        Task::LivePacksRecovery { executable } => packs::recovery(&executable),
        Task::ReceivePack { path } => packs::receive_pack(&path),
    }
}
