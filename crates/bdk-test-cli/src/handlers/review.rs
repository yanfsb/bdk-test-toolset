use crate::context::AppContext;
use crate::error::CliError;
use crate::handlers::AppCommand;
use crate::output::CommandOutput;
use async_trait::async_trait;
use bdk_review_engine::domain::{AiSlop, BdkRepo, PrTarget};
use bdk_review_engine::pipeline::hunt::HuntProviders;
use bdk_review_engine::pipeline::{run_pipeline_with_providers, PipelineConfig, StageProviders};
use bdk_review_engine::provider::cli::CliProvider;
use bdk_review_engine::provider::mock::MockProvider;
use bdk_review_engine::provider::{AgentProvider, ProviderConfig, ProvidersFile, ReviewRole};
use clap::Args;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

#[derive(Debug, Args)]
pub struct ReviewCmd {
    /// Target BDK repository (bdk_wallet, bdk, bdk-tx, bdk-cli).
    pub repo: String,

    /// Upstream pull request number.
    pub pr: u64,

    /// LLM provider identifier (claude, opencode, codex, codex-daybreak, cursor-agent, grok, mock, or custom name in --provider-config).
    #[arg(long, default_value = "claude")]
    pub provider: String,

    /// Optional TOML provider configuration file path.
    #[arg(long)]
    pub provider_config: Option<PathBuf>,

    /// Resume from the last completed pipeline stage.
    #[arg(long)]
    pub resume: bool,

    /// Skip GitHub (`gh`) queries and run purely against local git state.
    #[arg(long)]
    pub offline: bool,

    /// Optional pre-existing git worktree path for the PR.
    #[arg(long)]
    pub worktree: Option<PathBuf>,

    /// Base commit for the PR diff. Defaults to the merge base with the PR's GitHub base branch.
    /// Required with --offline.
    #[arg(long)]
    pub base_sha: Option<String>,

    /// Optional head commit SHA (defaults to `HEAD` in the worktree).
    #[arg(long)]
    pub head_sha: Option<String>,

    /// Optional directory for cross-run feedback memory (defaults to `<repro_dir>/.bdk-test/feedback`).
    #[arg(long)]
    pub feedback_dir: Option<PathBuf>,
}

fn git_rev_parse(dir: &Path, rev: &str) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--verify", rev])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if sha.is_empty() {
        None
    } else {
        Some(sha)
    }
}

fn git_output(dir: &Path, args: &[&str]) -> Result<String, CliError> {
    let output = Command::new("git").arg("-C").arg(dir).args(args).output()?;
    if !output.status.success() {
        return Err(CliError::CommandFailed {
            command: format!("git -C {} {}", dir.display(), args.join(" ")),
            exit_code: output.status.code().unwrap_or(1),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn resolve_base_sha(
    repo: BdkRepo,
    pr: u64,
    worktree_path: &Path,
    head_sha: &str,
    requested_base: Option<&str>,
    offline: bool,
) -> Result<String, CliError> {
    if let Some(requested_base) = requested_base {
        return git_rev_parse(worktree_path, &format!("{requested_base}^{{commit}}")).ok_or_else(
            || {
                CliError::InvalidArgument(format!(
                    "base commit '{requested_base}' is not available in {}",
                    worktree_path.display()
                ))
            },
        );
    }

    if offline {
        return Err(CliError::InvalidArgument(
            "offline review requires --base-sha <commit>; the PR base cannot be resolved without GitHub metadata".to_string(),
        ));
    }

    let pr_text = pr.to_string();
    let slug = repo.github_slug();
    let output = Command::new("gh")
        .args([
            "pr",
            "view",
            &pr_text,
            "--repo",
            &slug,
            "--json",
            "baseRefName,baseRefOid",
        ])
        .output()?;
    if !output.status.success() {
        return Err(CliError::CommandFailed {
            command: format!("gh pr view {pr_text} --repo {slug} --json baseRefName,baseRefOid"),
            exit_code: output.status.code().unwrap_or(1),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }

    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let base_ref_name = metadata
        .get("baseRefName")
        .and_then(serde_json::Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| {
            CliError::InvalidArgument(format!(
                "GitHub did not return a base branch for {slug} PR {pr}"
            ))
        })?;
    let base_ref_oid = metadata
        .get("baseRefOid")
        .and_then(serde_json::Value::as_str)
        .filter(|sha| !sha.is_empty())
        .ok_or_else(|| {
            CliError::InvalidArgument(format!(
                "GitHub did not return a base commit for {slug} PR {pr}"
            ))
        })?;

    let base_commit = if let Some(local_base) =
        git_rev_parse(worktree_path, &format!("{base_ref_oid}^{{commit}}"))
    {
        local_base
    } else {
        let remote_url = format!("https://github.com/{slug}.git");
        let exact_fetch = git_output(
            worktree_path,
            &["fetch", "--no-tags", &remote_url, base_ref_oid],
        );
        let fetched_exact = exact_fetch
            .ok()
            .and_then(|_| git_rev_parse(worktree_path, "FETCH_HEAD"));
        if let Some(fetched_exact) = fetched_exact.filter(|sha| sha == base_ref_oid) {
            fetched_exact
        } else {
            git_output(
                worktree_path,
                &["fetch", "--no-tags", &remote_url, base_ref_name],
            )?;
            git_rev_parse(worktree_path, &format!("{base_ref_oid}^{{commit}}"))
                .ok_or_else(|| {
                    CliError::InvalidArgument(format!(
                        "GitHub base commit {base_ref_oid} for {slug} PR {pr} is not available after fetching '{base_ref_name}'"
                    ))
                })?
        }
    };

    git_output(worktree_path, &["merge-base", head_sha, &base_commit])
}

fn cli_for_role(cfg: &ProviderConfig, role: ReviewRole) -> Arc<dyn AgentProvider> {
    Arc::new(CliProvider::new(cfg.for_role(role)))
}

fn build_provider(
    name: &str,
    config_path: Option<&Path>,
) -> Result<(StageProviders, usize), CliError> {
    if name == "mock" && config_path.is_none() {
        let empty_findings = "```json\n{\"findings\":[]}\n```";
        let empty_validated = "```json\n{\"validated\":[]}\n```";
        let mock = MockProvider::new("mock")
            .with_substring_response("adversarial", empty_validated)
            .with_response(empty_findings)
            .with_response(empty_findings)
            .with_response(empty_findings);
        return Ok((StageProviders::uniform(Arc::new(mock)), 1));
    }

    let cfg = if let Some(path) = config_path {
        let file = ProvidersFile::load(path)?;
        file.resolve(name)?
    } else {
        ProviderConfig::preset(name)?
    };
    let max_repair_turns = cfg.max_repair_turns;
    Ok((
        StageProviders {
            hunt: HuntProviders {
                repro: cli_for_role(&cfg, ReviewRole::HuntRepro),
                static_idioms: cli_for_role(&cfg, ReviewRole::HuntStaticIdioms),
                test_gaps: cli_for_role(&cfg, ReviewRole::HuntTestGaps),
            },
            validate: cli_for_role(&cfg, ReviewRole::Validate),
        },
        max_repair_turns,
    ))
}

#[async_trait]
impl AppCommand for ReviewCmd {
    async fn execute(&self, ctx: &AppContext) -> Result<CommandOutput, CliError> {
        let bdk_repo = BdkRepo::parse_repo(&self.repo).ok_or_else(|| CliError::InvalidRepo {
            repo: self.repo.clone(),
        })?;

        let provider_config_path = self
            .provider_config
            .as_deref()
            .map(|p| ctx.resolve_from_cwd(p));
        let (providers, max_repair_turns) =
            build_provider(&self.provider, provider_config_path.as_deref())?;

        let worktree_path = self
            .worktree
            .as_deref()
            .map(|p| ctx.resolve_from_cwd(p))
            .unwrap_or_else(|| ctx.repro_dir.clone());

        let head_sha = self
            .head_sha
            .clone()
            .or_else(|| git_rev_parse(&worktree_path, "HEAD"))
            .unwrap_or_else(|| "HEAD".to_string());
        let base_sha = resolve_base_sha(
            bdk_repo,
            self.pr,
            &worktree_path,
            &head_sha,
            self.base_sha.as_deref(),
            self.offline,
        )?;

        let pr_url = format!(
            "https://github.com/{}/pull/{}",
            bdk_repo.github_slug(),
            self.pr
        );

        let target = PrTarget {
            repo: bdk_repo,
            pr_number: self.pr,
            pr_url: pr_url.clone(),
            head_sha: head_sha.clone(),
            base_sha: base_sha.clone(),
            worktree_path,
            repro_dir: ctx.repro_dir.clone(),
        };

        let feedback_dir = self
            .feedback_dir
            .as_deref()
            .map(|p| ctx.resolve_from_cwd(p))
            .unwrap_or_else(|| ctx.repro_dir.join(".bdk-test").join("feedback"));

        let pipeline_cfg = PipelineConfig {
            resume: self.resume,
            offline: self.offline,
            max_repair_turns,
            feedback_dir,
            ai_slop: AiSlop::Low,
        };

        let result = run_pipeline_with_providers(&target, providers, &pipeline_cfg).await?;

        let stages_executed: Vec<&str> =
            result.stages_executed.iter().map(|s| s.as_str()).collect();
        let stages_resumed: Vec<&str> = result.stages_resumed.iter().map(|s| s.as_str()).collect();

        let text = format!(
            "bdk-test review: {} PR {} ({pr_url})\n  action: {:?}\n  ai_slop: {}\n  findings: {} ({} validated)\n  stages executed: {:?}\n  stages resumed: {:?}\n  review: {}\n  comments: {}",
            bdk_repo.as_str(),
            self.pr,
            result.draft.action,
            result.draft.ai_slop,
            result.hunt.findings.len(),
            result.validate.validated.len(),
            stages_executed,
            stages_resumed,
            result.draft.review_md_path.display(),
            result.draft.comments_md_path.display(),
        );

        let payload = json!({
            "status": "completed",
            "repo": bdk_repo.as_str(),
            "pr_number": self.pr,
            "pr_url": pr_url,
            "head_sha": head_sha,
            "base_sha": base_sha,
            "provider": self.provider,
            "resume": self.resume,
            "action": result.draft.action,
            "ai_slop": result.draft.ai_slop,
            "findings_count": result.hunt.findings.len(),
            "validated_count": result.validate.validated.len(),
            "duplicates_dropped": result.hunt.duplicates_dropped,
            "stages_executed": stages_executed,
            "stages_resumed": stages_resumed,
            "review_md": result.draft.review_md_path.display().to_string(),
            "comments_md": result.draft.comments_md_path.display().to_string(),
        });

        Ok(CommandOutput::ok(text, payload))
    }
}
