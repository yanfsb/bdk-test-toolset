use std::path::PathBuf;
use thiserror::Error;

/// Typed CLI error with explicit exit code mapping.
#[derive(Debug, Error)]
pub enum CliError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("unsupported repository '{repo}'; expected one of: bdk_wallet, bdk, bdk-tx, bdk-cli")]
    InvalidRepo { repo: String },

    #[error("local repository path for '{repo}' is not configured; set {env_var}")]
    RepoPathNotConfigured { repo: String, env_var: &'static str },

    #[error("configured repository path for '{repo}' does not exist: {}", path.display())]
    RepoPathMissing { repo: String, path: PathBuf },

    #[error("repro directory does not exist: {}", path.display())]
    ReproDirMissing { path: PathBuf },

    #[error("target directory already exists and is not empty: {}", path.display())]
    TargetAlreadyExists { path: PathBuf },

    #[error("no runnable repro found in {} (expected rust-repro/Cargo.toml or repro.sh)", path.display())]
    NoRunnableRepro { path: PathBuf },

    #[error("external command '{command}' failed with exit code {exit_code}: {stderr}")]
    CommandFailed {
        command: String,
        exit_code: i32,
        stderr: String,
    },

    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    #[error("review engine error: {0}")]
    Engine(#[from] bdk_review_engine::error::EngineError),
}

impl CliError {
    /// Map CLI errors to deterministic process exit codes.
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::InvalidRepo { .. } | Self::InvalidArgument(_) => 2,
            Self::CommandFailed { exit_code, .. } => {
                if *exit_code != 0 {
                    *exit_code
                } else {
                    1
                }
            }
            Self::Io(_)
            | Self::Json(_)
            | Self::RepoPathNotConfigured { .. }
            | Self::RepoPathMissing { .. }
            | Self::ReproDirMissing { .. }
            | Self::TargetAlreadyExists { .. }
            | Self::NoRunnableRepro { .. }
            | Self::Engine(_) => 1,
        }
    }
}
