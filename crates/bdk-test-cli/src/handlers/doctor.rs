use crate::context::{AppContext, REPO_ENV_VARS};
use crate::error::CliError;
use crate::handlers::AppCommand;
use crate::output::CommandOutput;
use async_trait::async_trait;
use clap::Args;
use serde::Serialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use tokio::process::Command;

const TOOL_CHECKS: [(&str, bool); 6] = [
    ("git", true),
    ("cargo", true),
    ("bitcoind", false),
    ("bitcoin-cli", false),
    ("gh", false),
    ("bdk-cli", false),
];

#[derive(Debug, Args)]
pub struct DoctorCmd {}

#[derive(Debug, Serialize)]
struct ToolStatus {
    required: bool,
    found: bool,
    path: Option<String>,
    version: Option<String>,
}

#[derive(Debug, Serialize)]
struct RepoPathStatus {
    repo: String,
    configured: bool,
    path: Option<String>,
    exists: bool,
}

#[async_trait]
impl AppCommand for DoctorCmd {
    async fn execute(&self, ctx: &AppContext) -> Result<CommandOutput, CliError> {
        let mut tools = BTreeMap::new();
        let mut ready = true;

        for (name, required) in TOOL_CHECKS {
            let found_path = find_in_path(name);
            let version = match &found_path {
                Some(path) => probe_version(path).await,
                None => None,
            };
            let found = found_path.is_some();
            if required && !found {
                ready = false;
            }
            tools.insert(
                name.to_string(),
                ToolStatus {
                    required,
                    found,
                    path: found_path.map(|p| p.display().to_string()),
                    version,
                },
            );
        }

        let mut paths = BTreeMap::new();
        for (repo, env_var) in REPO_ENV_VARS {
            let configured_path = ctx.repo_path(repo);
            let exists = configured_path.is_some_and(Path::exists);
            paths.insert(
                env_var.to_string(),
                RepoPathStatus {
                    repo: repo.as_str().to_string(),
                    configured: configured_path.is_some(),
                    path: configured_path.map(|p| p.display().to_string()),
                    exists,
                },
            );
        }

        let text = render_doctor_text(ready, &ctx.toolset_dir, &tools, &paths);
        let payload = json!({
            "ready": ready,
            "toolset_dir": ctx.toolset_dir.display().to_string(),
            "tools": tools,
            "paths": paths,
        });
        let exit_code = if ready { 0 } else { 1 };

        Ok(CommandOutput::with_exit_code(text, payload, exit_code))
    }
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

async fn probe_version(path: &Path) -> Option<String> {
    let output = Command::new(path).arg("--version").output().await.ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    stdout
        .lines()
        .chain(stderr.lines())
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(ToOwned::to_owned)
}

fn render_doctor_text(
    ready: bool,
    toolset_dir: &Path,
    tools: &BTreeMap<String, ToolStatus>,
    paths: &BTreeMap<String, RepoPathStatus>,
) -> String {
    let mut out = String::new();
    let status_label = if ready { "ready" } else { "not ready" };
    let _ = writeln!(out, "bdk-test doctor: {status_label}");
    let _ = writeln!(out, "Toolset dir: {}", toolset_dir.display());
    let _ = writeln!(out, "\nTools:");
    for (name, status) in tools {
        let kind = if status.required {
            "required"
        } else {
            "optional"
        };
        let state = if status.found { "ok" } else { "missing" };
        let detail = status
            .version
            .as_deref()
            .or(status.path.as_deref())
            .unwrap_or("-");
        let _ = writeln!(out, "  - {name} ({kind}): {state} ({detail})");
    }

    let _ = writeln!(out, "\nRepository paths:");
    for (env_var, status) in paths {
        let state = match (&status.path, status.exists) {
            (Some(p), true) => format!("ok ({p})"),
            (Some(p), false) => format!("missing on disk ({p})"),
            (None, _) => "unset".to_string(),
        };
        let _ = writeln!(out, "  - {env_var} [{}]: {state}", status.repo);
    }

    out.trim_end().to_string()
}
