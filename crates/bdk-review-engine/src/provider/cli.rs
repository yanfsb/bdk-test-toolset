use crate::error::{EngineError, Result};
use crate::provider::{AgentProvider, ProviderConfig};
use async_trait::async_trait;
use chrono::Utc;
use serde_json::json;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::fs::{File, OpenOptions};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::Mutex;

/// Agent provider backed by a local CLI binary invoked via `tokio::process::Command`.
#[derive(Debug, Clone)]
pub struct CliProvider {
    config: ProviderConfig,
}

impl CliProvider {
    pub fn new(config: ProviderConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &ProviderConfig {
        &self.config
    }
}

#[async_trait]
impl AgentProvider for CliProvider {
    fn name(&self) -> &str {
        &self.config.name
    }

    async fn run_prompt(
        &self,
        prompt: &str,
        cwd: &Path,
        log_path: Option<&Path>,
    ) -> Result<String> {
        let log_file = match log_path {
            Some(path) => Some(Arc::new(Mutex::new(open_log_file(path).await?))),
            None => None,
        };

        let uses_placeholder = self.config.args.iter().any(|a| a.contains("{prompt}"));
        let resolved_args: Vec<String> = self
            .config
            .args
            .iter()
            .map(|arg| arg.replace("{prompt}", prompt))
            .collect();

        write_log_event(
            &log_file,
            json!({
                "ts": Utc::now().to_rfc3339(),
                "event": "start",
                "provider": self.config.name,
                "command": self.config.command,
                "cwd": cwd.display().to_string(),
            }),
        )
        .await;

        let mut cmd = Command::new(&self.config.command);
        cmd.args(&resolved_args)
            .current_dir(cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(if uses_placeholder {
                Stdio::null()
            } else {
                Stdio::piped()
            });

        let mut child = cmd.spawn().map_err(|e| EngineError::Provider {
            provider: self.config.name.clone(),
            message: format!("failed to spawn '{}': {e}", self.config.command),
        })?;

        if !uses_placeholder {
            if let Some(mut stdin) = child.stdin.take() {
                if let Err(e) = stdin.write_all(prompt.as_bytes()).await {
                    if e.kind() != std::io::ErrorKind::BrokenPipe {
                        return Err(EngineError::Provider {
                            provider: self.config.name.clone(),
                            message: format!("failed to write prompt to stdin: {e}"),
                        });
                    }
                }
                let _ = stdin.shutdown().await;
            }
        }

        let stdout = child.stdout.take().ok_or_else(|| EngineError::Provider {
            provider: self.config.name.clone(),
            message: "child stdout pipe unavailable".to_string(),
        })?;
        let stderr = child.stderr.take().ok_or_else(|| EngineError::Provider {
            provider: self.config.name.clone(),
            message: "child stderr pipe unavailable".to_string(),
        })?;

        let timeout_duration = Duration::from_secs(self.config.timeout_secs);
        let provider_name = self.config.name.clone();

        let execution = async {
            let stdout_log = log_file.clone();
            let stderr_log = log_file.clone();
            let stdout_task = read_stream_lines(stdout, "stdout", stdout_log);
            let stderr_task = read_stream_lines(stderr, "stderr", stderr_log);

            let (stdout_res, stderr_res, status_res) =
                tokio::join!(stdout_task, stderr_task, child.wait());

            let stdout_buf = stdout_res.map_err(|e| EngineError::Provider {
                provider: provider_name.clone(),
                message: format!("failed reading stdout: {e}"),
            })?;
            let stderr_buf = stderr_res.map_err(|e| EngineError::Provider {
                provider: provider_name.clone(),
                message: format!("failed reading stderr: {e}"),
            })?;
            let status = status_res.map_err(|e| EngineError::Provider {
                provider: provider_name.clone(),
                message: format!("failed waiting on child process: {e}"),
            })?;

            Ok::<_, EngineError>((stdout_buf, stderr_buf, status))
        };

        let (stdout_buf, stderr_buf, status) =
            match tokio::time::timeout(timeout_duration, execution).await {
                Ok(result) => result?,
                Err(_) => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    write_log_event(
                        &log_file,
                        json!({
                            "ts": Utc::now().to_rfc3339(),
                            "event": "timeout",
                            "provider": self.config.name,
                            "timeout_secs": self.config.timeout_secs,
                        }),
                    )
                    .await;
                    return Err(EngineError::Timeout {
                        provider: self.config.name.clone(),
                        timeout_secs: self.config.timeout_secs,
                    });
                }
            };

        write_log_event(
            &log_file,
            json!({
                "ts": Utc::now().to_rfc3339(),
                "event": "exit",
                "provider": self.config.name,
                "exit_code": status.code(),
            }),
        )
        .await;

        if !status.success() {
            return Err(EngineError::CommandFailed {
                cmd: self.config.command.clone(),
                code: status.code(),
                stderr: stderr_buf,
            });
        }

        Ok(stdout_buf)
    }
}

async fn open_log_file(path: &Path) -> Result<File> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|source| EngineError::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
        }
    }

    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .await
        .map_err(|source| EngineError::Io {
            path: path.to_path_buf(),
            source,
        })
}

async fn write_log_event(log_file: &Option<Arc<Mutex<File>>>, event: serde_json::Value) {
    if let Some(file_mutex) = log_file {
        if let Ok(mut line) = serde_json::to_string(&event) {
            line.push('\n');
            let mut file = file_mutex.lock().await;
            let _ = file.write_all(line.as_bytes()).await;
            let _ = file.flush().await;
        }
    }
}

async fn read_stream_lines<R>(
    reader: R,
    stream_name: &'static str,
    log_file: Option<Arc<Mutex<File>>>,
) -> std::io::Result<String>
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut lines = BufReader::new(reader).lines();
    let mut collected = String::new();

    while let Some(line) = lines.next_line().await? {
        write_log_event(
            &log_file,
            json!({
                "ts": Utc::now().to_rfc3339(),
                "event": stream_name,
                "line": line,
            }),
        )
        .await;

        if !collected.is_empty() {
            collected.push('\n');
        }
        collected.push_str(&line);
    }

    Ok(collected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn cli_provider_pipes_stdin_and_logs_jsonl() {
        let dir = TempDir::new().expect("tempdir");
        let log_path = dir.path().join("logs/agent.jsonl");

        let cfg = ProviderConfig {
            name: "cat-test".to_string(),
            command: "cat".to_string(),
            args: vec![],
            timeout_secs: 10,
            max_repair_turns: 0,
            model: None,
            models: Default::default(),
        };
        let provider = CliProvider::new(cfg);

        let out = provider
            .run_prompt("hello from stdin", dir.path(), Some(&log_path))
            .await
            .expect("cat should succeed");
        assert_eq!(out, "hello from stdin");

        let log_raw = std::fs::read_to_string(&log_path).expect("log file should exist");
        let events: Vec<serde_json::Value> = log_raw
            .lines()
            .map(|l| serde_json::from_str(l).expect("valid jsonl"))
            .collect();
        assert!(events.iter().any(|e| e["event"] == "start"));
        assert!(events
            .iter()
            .any(|e| e["event"] == "stdout" && e["line"] == "hello from stdin"));
        assert!(events
            .iter()
            .any(|e| e["event"] == "exit" && e["exit_code"] == 0));
    }

    #[tokio::test]
    async fn cli_provider_supports_prompt_arg_placeholder() {
        let dir = TempDir::new().expect("tempdir");
        let cfg = ProviderConfig {
            name: "echo-test".to_string(),
            command: "printf".to_string(),
            args: vec!["%s".to_string(), "{prompt}".to_string()],
            timeout_secs: 10,
            max_repair_turns: 0,
            model: None,
            models: Default::default(),
        };
        let provider = CliProvider::new(cfg);

        let out = provider
            .run_prompt("via-arg", dir.path(), None)
            .await
            .expect("printf should succeed");
        assert_eq!(out, "via-arg");
    }

    #[tokio::test]
    async fn cli_provider_enforces_timeout() {
        let dir = TempDir::new().expect("tempdir");
        let cfg = ProviderConfig {
            name: "sleep-test".to_string(),
            command: "sleep".to_string(),
            args: vec!["5".to_string()],
            timeout_secs: 1,
            max_repair_turns: 0,
            model: None,
            models: Default::default(),
        };
        let provider = CliProvider::new(cfg);

        let err = provider
            .run_prompt("ignored", dir.path(), None)
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            EngineError::Timeout {
                timeout_secs: 1,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn cli_provider_returns_command_failed_on_nonzero_exit() {
        let dir = TempDir::new().expect("tempdir");
        let cfg = ProviderConfig {
            name: "sh-fail".to_string(),
            command: "sh".to_string(),
            args: vec!["-c".to_string(), "echo boom >&2; exit 42".to_string()],
            timeout_secs: 10,
            max_repair_turns: 0,
            model: None,
            models: Default::default(),
        };
        let provider = CliProvider::new(cfg);

        let err = provider
            .run_prompt("ignored", dir.path(), None)
            .await
            .unwrap_err();
        match err {
            EngineError::CommandFailed { code, stderr, .. } => {
                assert_eq!(code, Some(42));
                assert!(stderr.contains("boom"));
            }
            other => panic!("expected CommandFailed, got {other:?}"),
        }
    }
}
