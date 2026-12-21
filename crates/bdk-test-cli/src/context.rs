use crate::error::CliError;
use crate::output::OutputFormat;
use bdk_review_engine::domain::BdkRepo;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Supported environment variable mappings for local BDK repository checkouts.
pub const REPO_ENV_VARS: [(BdkRepo, &str); 4] = [
    (BdkRepo::Bdk, "BDK_REPO"),
    (BdkRepo::BdkWallet, "BDK_WALLET_REPO"),
    (BdkRepo::BdkCli, "BDK_CLI_REPO"),
    (BdkRepo::BdkTx, "BDK_TX_REPO"),
];

/// Shared execution context passed to all command handlers.
#[derive(Debug, Clone)]
pub struct AppContext {
    pub repro_dir: PathBuf,
    pub format: OutputFormat,
    pub toolset_dir: PathBuf,
    pub cwd: PathBuf,
    pub repo_paths: BTreeMap<String, PathBuf>,
}

impl AppContext {
    /// Build `AppContext` from parsed CLI flags and process environment.
    pub fn from_cli(repro_dir: Option<PathBuf>, format: OutputFormat) -> Result<Self, CliError> {
        let cwd = std::env::current_dir()?;
        let repro_dir = match repro_dir {
            Some(path) if path.is_absolute() => path,
            Some(path) => cwd.join(path),
            None => cwd.clone(),
        };

        let toolset_dir = std::env::var_os("BDK_TOOLSET_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|exe| exe.parent().map(Path::to_path_buf))
            })
            .unwrap_or_else(|| cwd.clone());

        let mut repo_paths = BTreeMap::new();
        for (repo, env_var) in REPO_ENV_VARS {
            if let Some(val) = std::env::var_os(env_var).filter(|v| !v.is_empty()) {
                repo_paths.insert(repo.as_str().to_string(), PathBuf::from(val));
            }
        }

        Ok(Self {
            repro_dir,
            format,
            toolset_dir,
            cwd,
            repo_paths,
        })
    }

    /// Return the environment variable name associated with a `BdkRepo`.
    pub fn env_var_for(repo: BdkRepo) -> &'static str {
        match repo {
            BdkRepo::Bdk => "BDK_REPO",
            BdkRepo::BdkWallet => "BDK_WALLET_REPO",
            BdkRepo::BdkCli => "BDK_CLI_REPO",
            BdkRepo::BdkTx => "BDK_TX_REPO",
        }
    }

    /// Look up the configured local path for a repository, if set.
    pub fn repo_path(&self, repo: BdkRepo) -> Option<&Path> {
        self.repo_paths.get(repo.as_str()).map(PathBuf::as_path)
    }

    /// Require that a repository's local path is configured and exists on disk.
    pub fn require_repo_path(&self, repo: BdkRepo) -> Result<&Path, CliError> {
        let path = self
            .repo_path(repo)
            .ok_or_else(|| CliError::RepoPathNotConfigured {
                repo: repo.as_str().to_string(),
                env_var: Self::env_var_for(repo),
            })?;
        if !path.exists() {
            return Err(CliError::RepoPathMissing {
                repo: repo.as_str().to_string(),
                path: path.to_path_buf(),
            });
        }
        Ok(path)
    }

    /// Resolve a potentially relative path against the caller's working directory.
    pub fn resolve_from_cwd(&self, path: &Path) -> PathBuf {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.cwd.join(path)
        }
    }
}
