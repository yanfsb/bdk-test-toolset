use crate::context::AppContext;
use crate::error::CliError;
use crate::handlers::AppCommand;
use crate::output::CommandOutput;
use async_trait::async_trait;
use bdk_review_engine::domain::BdkRepo;
use clap::Args;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use tokio::process::Command;

#[derive(Debug, Args)]
pub struct CheckoutCmd {
    /// Target BDK repository (bdk_wallet, bdk, bdk-tx, bdk-cli).
    pub repo: String,

    /// Upstream pull request number.
    pub pr: u64,

    /// Worktree path (defaults to <repro_dir>/.worktrees/<repo>-pr<N>).
    #[arg(long)]
    pub worktree: Option<PathBuf>,
}

#[async_trait]
impl AppCommand for CheckoutCmd {
    async fn execute(&self, ctx: &AppContext) -> Result<CommandOutput, CliError> {
        let bdk_repo = BdkRepo::parse_repo(&self.repo).ok_or_else(|| CliError::InvalidRepo {
            repo: self.repo.clone(),
        })?;
        let repo_path = ctx.require_repo_path(bdk_repo)?;

        let worktree_path = match &self.worktree {
            Some(path) => ctx.resolve_from_cwd(path),
            None => ctx.repro_dir.join(".worktrees").join(format!(
                "{}-pr{}",
                bdk_repo.as_str(),
                self.pr
            )),
        };

        let pr_ref = format!("pull/{}/head", self.pr);
        run_git(repo_path, &["fetch", "origin", &pr_ref]).await?;
        let head_sha = run_git(repo_path, &["rev-parse", "FETCH_HEAD"])
            .await?
            .trim()
            .to_string();

        if worktree_path.join(".git").exists() {
            run_git(&worktree_path, &["checkout", "--detach", &head_sha]).await?;
        } else {
            if let Some(parent) = worktree_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let wt_str = worktree_path.to_string_lossy().into_owned();
            run_git(
                repo_path,
                &["worktree", "add", "--detach", &wt_str, &head_sha],
            )
            .await?;
        }

        let text = format!(
            "Checked out {} PR {} ({}) at {}",
            bdk_repo.as_str(),
            self.pr,
            head_sha,
            worktree_path.display()
        );
        let payload = json!({
            "status": "ok",
            "repo": bdk_repo.as_str(),
            "pr_number": self.pr,
            "repo_path": repo_path.display().to_string(),
            "worktree_path": worktree_path.display().to_string(),
            "head_sha": head_sha,
        });

        Ok(CommandOutput::ok(text, payload))
    }
}

async fn run_git(dir: &Path, args: &[&str]) -> Result<String, CliError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .await?;

    if !output.status.success() {
        let exit_code = output.status.code().unwrap_or(1);
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(CliError::CommandFailed {
            command: format!("git -C {} {}", dir.display(), args.join(" ")),
            exit_code,
            stderr,
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
