pub mod cli;
pub mod mock;

use crate::error::{EngineError, Result};
use crate::json_block::{extract_json_block, validate_against_schema};
use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

pub const DEFAULT_TIMEOUT_SECS: u64 = 300;
pub const DEFAULT_MAX_REPAIR_TURNS: usize = 2;

fn default_timeout_secs() -> u64 {
    DEFAULT_TIMEOUT_SECS
}

fn default_max_repair_turns() -> usize {
    DEFAULT_MAX_REPAIR_TURNS
}

/// Configuration for a CLI-backed agent provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderConfig {
    #[serde(default)]
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    #[serde(default = "default_max_repair_turns")]
    pub max_repair_turns: usize,
}

impl ProviderConfig {
    /// Return a built-in provider preset configuration.
    pub fn preset(name: &str) -> Result<Self> {
        match name {
            "claude" => Ok(Self {
                name: "claude".to_string(),
                command: "claude".to_string(),
                args: vec![
                    "-p".to_string(),
                    "--output-format".to_string(),
                    "text".to_string(),
                ],
                timeout_secs: DEFAULT_TIMEOUT_SECS,
                max_repair_turns: DEFAULT_MAX_REPAIR_TURNS,
            }),
            "opencode" => Ok(Self {
                name: "opencode".to_string(),
                command: "opencode".to_string(),
                args: vec!["run".to_string()],
                timeout_secs: DEFAULT_TIMEOUT_SECS,
                max_repair_turns: DEFAULT_MAX_REPAIR_TURNS,
            }),
            "codex" => Ok(Self {
                name: "codex".to_string(),
                command: "codex".to_string(),
                args: vec![
                    "exec".to_string(),
                    "--skip-git-repo-check".to_string(),
                    "--sandbox".to_string(),
                    "read-only".to_string(),
                    "-".to_string(),
                ],
                timeout_secs: DEFAULT_TIMEOUT_SECS,
                max_repair_turns: DEFAULT_MAX_REPAIR_TURNS,
            }),
            "codex-daybreak" => Ok(Self {
                name: "codex-daybreak".to_string(),
                command: "codex".to_string(),
                args: vec![
                    "exec".to_string(),
                    "--skip-git-repo-check".to_string(),
                    "--sandbox".to_string(),
                    "read-only".to_string(),
                    "--cyber-access-program".to_string(),
                    "daybreak_blue".to_string(),
                    "-".to_string(),
                ],
                timeout_secs: DEFAULT_TIMEOUT_SECS,
                max_repair_turns: DEFAULT_MAX_REPAIR_TURNS,
            }),
            "cursor-agent" => Ok(Self {
                name: "cursor-agent".to_string(),
                command: "cursor-agent".to_string(),
                args: vec![
                    "-p".to_string(),
                    "--output-format".to_string(),
                    "text".to_string(),
                ],
                timeout_secs: DEFAULT_TIMEOUT_SECS,
                max_repair_turns: DEFAULT_MAX_REPAIR_TURNS,
            }),
            other => Err(EngineError::UnknownProvider(other.to_string())),
        }
    }
}

/// TOML file containing named `[providers.<name>]` entries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvidersFile {
    #[serde(default)]
    pub providers: BTreeMap<String, ProviderConfig>,
}

impl ProvidersFile {
    /// Parse a `ProvidersFile` from a TOML string, normalizing missing `name` fields
    /// from the table key.
    pub fn from_toml_str(raw: &str) -> Result<Self> {
        let mut parsed: Self = toml::from_str(raw)?;
        for (key, cfg) in &mut parsed.providers {
            if cfg.name.is_empty() {
                cfg.name = key.clone();
            }
        }
        Ok(parsed)
    }

    /// Load a `ProvidersFile` from disk.
    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path).map_err(|source| EngineError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml_str(&raw)
    }

    /// Look up a named provider from this file, falling back to built-in presets if absent.
    pub fn resolve(&self, name: &str) -> Result<ProviderConfig> {
        if let Some(cfg) = self.providers.get(name) {
            return Ok(cfg.clone());
        }
        ProviderConfig::preset(name)
    }
}

/// Abstraction over an LLM agent backend capable of executing a prompt.
#[async_trait]
pub trait AgentProvider: Send + Sync {
    fn name(&self) -> &str;

    async fn run_prompt(&self, prompt: &str, cwd: &Path, log_path: Option<&Path>)
        -> Result<String>;
}

/// Execute a prompt and parse a structured response validated against `schema`.
///
/// If JSON extraction, JSON Schema validation, or serde deserialization fails, runs up
/// to `max_repair_turns` repair prompts containing the exact error message.
pub async fn run_structured<T: DeserializeOwned>(
    provider: &dyn AgentProvider,
    prompt: &str,
    schema: &Value,
    cwd: &Path,
    log_path: Option<&Path>,
    max_repair_turns: usize,
) -> Result<T> {
    let mut current_prompt = prompt.to_string();

    for attempt in 0..=max_repair_turns {
        let raw = provider.run_prompt(&current_prompt, cwd, log_path).await?;

        let parsed = extract_json_block(&raw).and_then(|val| {
            validate_against_schema(&val, schema)?;
            serde_json::from_value::<T>(val).map_err(EngineError::from)
        });

        match parsed {
            Ok(value) => return Ok(value),
            Err(err) if attempt < max_repair_turns => {
                let err_msg = err.to_string();
                let schema_str =
                    serde_json::to_string_pretty(schema).unwrap_or_else(|_| schema.to_string());
                current_prompt = format!(
                    "Your previous response could not be parsed or validated.\n\
                     Error: {err_msg}\n\n\
                     Please respond with ONLY a valid JSON object inside a ```json ... ``` fenced block \
                     that conforms strictly to this JSON Schema:\n\
                     ```json\n{schema_str}\n```\n\n\
                     Original task:\n{prompt}"
                );
            }
            Err(err) => return Err(err),
        }
    }

    Err(EngineError::MissingJsonBlock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::mock::MockProvider;
    use serde_json::json;
    use tempfile::TempDir;

    #[derive(Debug, PartialEq, Eq, Deserialize)]
    struct SampleOut {
        status: String,
        count: u32,
    }

    #[test]
    fn presets_cover_all_supported_providers() {
        for name in ["claude", "opencode", "codex", "cursor-agent"] {
            let cfg = ProviderConfig::preset(name).expect("preset should exist");
            assert_eq!(cfg.name, name);
            assert!(!cfg.command.is_empty());
        }

        let err = ProviderConfig::preset("nonexistent").unwrap_err();
        assert!(matches!(err, EngineError::UnknownProvider(_)));
    }

    #[test]
    fn providers_file_loads_toml_and_fills_names() {
        let toml_str = r#"
[providers.custom]
command = "my-agent"
args = ["--json", "{prompt}"]
timeout_secs = 45
max_repair_turns = 3
"#;
        let file = ProvidersFile::from_toml_str(toml_str).expect("parse toml");
        let cfg = file.resolve("custom").expect("resolve custom");
        assert_eq!(cfg.name, "custom");
        assert_eq!(cfg.command, "my-agent");
        assert_eq!(cfg.args, vec!["--json", "{prompt}"]);
        assert_eq!(cfg.timeout_secs, 45);
        assert_eq!(cfg.max_repair_turns, 3);

        let fallback = file.resolve("claude").expect("fallback preset");
        assert_eq!(fallback.command, "claude");
    }

    #[tokio::test]
    async fn run_structured_repairs_malformed_and_schema_invalid_outputs() {
        let schema = json!({
            "type": "object",
            "required": ["status", "count"],
            "properties": {
                "status": { "type": "string" },
                "count": { "type": "integer" }
            }
        });

        let provider = MockProvider::new("mock")
            .with_response("not json at all")
            .with_response("```json\n{\"status\": \"ok\"}\n```")
            .with_response("```json\n{\"status\": \"ok\", \"count\": 7}\n```");

        let dir = TempDir::new().expect("tempdir");
        let out: SampleOut = run_structured(&provider, "analyze PR", &schema, dir.path(), None, 2)
            .await
            .expect("should succeed on third attempt");

        assert_eq!(
            out,
            SampleOut {
                status: "ok".to_string(),
                count: 7
            }
        );

        let prompts = provider.recorded_prompts();
        assert_eq!(prompts.len(), 3);
        assert!(prompts[1].contains("no valid JSON block"));
        assert!(prompts[2].contains("JSON schema validation failed"));
    }

    #[tokio::test]
    async fn run_structured_fails_when_repair_turns_exhausted() {
        let schema = json!({
            "type": "object",
            "required": ["status", "count"]
        });

        let provider = MockProvider::new("mock")
            .with_response("bad 1")
            .with_response("bad 2");

        let dir = TempDir::new().expect("tempdir");
        let err = run_structured::<SampleOut>(&provider, "task", &schema, dir.path(), None, 1)
            .await
            .unwrap_err();
        assert!(matches!(err, EngineError::MissingJsonBlock));
        assert_eq!(provider.call_count(), 2);
    }
}
