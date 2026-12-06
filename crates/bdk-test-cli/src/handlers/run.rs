use crate::context::AppContext;
use crate::error::CliError;
use crate::handlers::AppCommand;
use crate::output::CommandOutput;
use async_trait::async_trait;
use bdk_review_engine::domain::{BuildInfo, CheckoutStatus, RunReportV2};
use chrono::Utc;
use clap::Args;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use tokio::process::Command;

#[derive(Debug, Args)]
pub struct RunCmd {
    /// Optional path to write the schema v2 JSON run report (relative paths resolve against CWD).
    #[arg(long)]
    pub report: Option<PathBuf>,

    /// Additional arguments forwarded to the underlying repro runner.
    #[arg(last = true)]
    pub args: Vec<String>,
}

enum ReproRunner {
    Rust { manifest_path: PathBuf },
    LegacyScript { script_path: PathBuf },
}

#[async_trait]
impl AppCommand for RunCmd {
    async fn execute(&self, ctx: &AppContext) -> Result<CommandOutput, CliError> {
        if !ctx.repro_dir.is_dir() {
            return Err(CliError::ReproDirMissing {
                path: ctx.repro_dir.clone(),
            });
        }

        let runner = select_runner(&ctx.repro_dir)?;
        let started_at = Utc::now();

        let (backend, backend_strategy, script, argv, output) = match runner {
            ReproRunner::Rust { manifest_path } => {
                let manifest_str = manifest_path.display().to_string();
                let mut cmd = Command::new("cargo");
                cmd.arg("test")
                    .arg("--manifest-path")
                    .arg(&manifest_path)
                    .current_dir(&ctx.repro_dir);
                let mut argv = vec![
                    "cargo".to_string(),
                    "test".to_string(),
                    "--manifest-path".to_string(),
                    manifest_str.clone(),
                ];
                if !self.args.is_empty() {
                    cmd.args(&self.args);
                    argv.extend(self.args.iter().cloned());
                }
                let output = cmd.output().await?;
                ("cargo", "rust-repro", manifest_str, argv, output)
            }
            ReproRunner::LegacyScript { script_path } => {
                let script_str = script_path.display().to_string();
                let mut cmd = Command::new("bash");
                cmd.arg(&script_path)
                    .args(&self.args)
                    .current_dir(&ctx.repro_dir);
                let mut argv = vec!["bash".to_string(), script_str.clone()];
                argv.extend(self.args.iter().cloned());
                let output = cmd.output().await?;
                ("bash", "legacy-script", script_str, argv, output)
            }
        };

        let finished_at = Utc::now();
        let duration_seconds = (finished_at - started_at).num_seconds().max(0) as u64;
        let exit_code = output.status.code().unwrap_or(1);
        let status = if exit_code == 0 {
            "passed".to_string()
        } else {
            "failed".to_string()
        };

        let checkouts = collect_checkouts(ctx).await;

        let report = RunReportV2 {
            schema_version: 2,
            command: "run".to_string(),
            repro_dir: ctx.repro_dir.display().to_string(),
            toolset_version: env!("CARGO_PKG_VERSION").to_string(),
            backend: backend.to_string(),
            backend_strategy: backend_strategy.to_string(),
            build: BuildInfo::default(),
            script,
            argv,
            log_path: None,
            status: status.clone(),
            exit_code,
            started_at,
            finished_at,
            duration_seconds,
            checkouts,
        };

        if let Some(report_arg) = &self.report {
            let report_path = ctx.resolve_from_cwd(report_arg);
            if let Some(parent) = report_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let json_bytes = serde_json::to_string_pretty(&report)?;
            fs::write(&report_path, format!("{json_bytes}\n"))?;
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let mut text = format!(
            "bdk-test run: {status} (exit_code={exit_code}, strategy={backend_strategy}, duration={duration_seconds}s)"
        );
        if !stdout.trim().is_empty() {
            text.push_str("\n\n--- stdout ---\n");
            text.push_str(stdout.trim_end());
        }
        if !stderr.trim().is_empty() {
            text.push_str("\n\n--- stderr ---\n");
            text.push_str(stderr.trim_end());
        }

        let payload = serde_json::to_value(&report)?;
        Ok(CommandOutput::with_exit_code(text, payload, exit_code))
    }
}

fn select_runner(repro_dir: &Path) -> Result<ReproRunner, CliError> {
    let rust_manifest = repro_dir.join("rust-repro").join("Cargo.toml");
    let legacy_script = repro_dir.join("repro.sh");

    if rust_manifest.is_file() {
        Ok(ReproRunner::Rust {
            manifest_path: rust_manifest,
        })
    } else if legacy_script.is_file() {
        Ok(ReproRunner::LegacyScript {
            script_path: legacy_script,
        })
    } else {
        Err(CliError::NoRunnableRepro {
            path: repro_dir.to_path_buf(),
        })
    }
}

async fn collect_checkouts(ctx: &AppContext) -> BTreeMap<String, CheckoutStatus> {
    let mut checkouts = BTreeMap::new();
    for (repo, path) in &ctx.repo_paths {
        let present = path.exists();
        let (sha, dirty) = if present {
            (git_head_sha(path).await, git_is_dirty(path).await)
        } else {
            (None, None)
        };
        checkouts.insert(
            repo.clone(),
            CheckoutStatus {
                path: path.display().to_string(),
                present,
                sha,
                dirty,
            },
        );
    }
    checkouts
}

async fn git_head_sha(path: &Path) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "HEAD"])
        .output()
        .await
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

async fn git_is_dirty(path: &Path) -> Option<bool> {
    let out = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["status", "--porcelain"])
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(!String::from_utf8_lossy(&out.stdout).trim().is_empty())
}
