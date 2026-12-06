use crate::handlers::{
    checkout::CheckoutCmd, doctor::DoctorCmd, new::NewCmd, review::ReviewCmd, run::RunCmd,
    verify::VerifyCmd,
};
use crate::output::OutputFormat;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

/// BDK PR review reproduction and multi-agent review CLI.
#[derive(Debug, Parser)]
#[command(
    name = "bdk-test",
    version,
    about = "BDK PR review reproduction and multi-agent review CLI"
)]
pub struct Cli {
    /// Path to the repro directory (defaults to current working directory).
    #[arg(long, global = true, value_name = "PATH")]
    pub repro_dir: Option<PathBuf>,

    /// Output format (text or json).
    #[arg(long, global = true, value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Check required/optional tooling and configured local repository paths.
    Doctor(DoctorCmd),

    /// Scaffold a new PR review reproduction directory.
    New(NewCmd),

    /// Fetch a GitHub PR head and create/update a detached git worktree.
    Checkout(CheckoutCmd),

    /// Execute the reproduction (Rust repro by default, or legacy repro.sh).
    Run(RunCmd),

    /// Verify review artifacts and optional run report against the bdk-reviews contract.
    Verify(VerifyCmd),

    /// Run the multi-agent PR review pipeline (stub until pipeline wiring).
    Review(ReviewCmd),
}
