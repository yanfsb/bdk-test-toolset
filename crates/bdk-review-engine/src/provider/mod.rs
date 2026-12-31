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

/// Pipeline role used when selecting a per-role model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewRole {
    Recon,
    HuntRepro,
    HuntStaticIdioms,
    HuntTestGaps,
    Validate,
    Draft,
}

/// Optional per-role model overrides. Unset roles fall back to `model`, then
/// the CLI default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleModels {
    #[serde(default)]
    pub recon: Option<String>,
    #[serde(default)]
    pub hunt: Option<String>,
    #[serde(default)]
    pub hunt_repro: Option<String>,
    #[serde(default)]
    pub hunt_static_idioms: Option<String>,
    #[serde(default)]
    pub hunt_test_gaps: Option<String>,
    #[serde(default)]
    pub validate: Option<String>,
    #[serde(default)]
    pub draft: Option<String>,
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
    /// Default model id passed as `--model` when set.
    #[serde(default)]
    pub model: Option<String>,
    /// Per-role model ids. Existing configs that omit this table stay valid.
    #[serde(default)]
    pub models: RoleModels,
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
                model: None,
                models: RoleModels::default(),
            }),
            "opencode" => Ok(Self {
                name: "opencode".to_string(),
                command: "opencode".to_string(),
                args: vec!["run".to_string()],
                timeout_secs: DEFAULT_TIMEOUT_SECS,
                max_repair_turns: DEFAULT_MAX_REPAIR_TURNS,
                model: None,
                models: RoleModels::default(),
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
                model: None,
                models: RoleModels::default(),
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
                model: None,
                models: RoleModels::default(),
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
                model: None,
                models: RoleModels::default(),
            }),
            "grok" => Ok(Self {
                name: "grok".to_string(),
                command: "grok".to_string(),
                args: vec![
                    "--no-auto-update".to_string(),
                    "--output-format".to_string(),
                    "plain".to_string(),
                    "--permission-mode".to_string(),
                    "dontAsk".to_string(),
                    "--allow".to_string(),
                    "Read".to_string(),
                    "--allow".to_string(),
                    "Grep".to_string(),
                    "--sandbox".to_string(),
                    "read-only".to_string(),
                    "-p".to_string(),
                    "{prompt}".to_string(),
                ],
                timeout_secs: DEFAULT_TIMEOUT_SECS,
                max_repair_turns: DEFAULT_MAX_REPAIR_TURNS,
                model: None,
                models: RoleModels::default(),
            }),
            other => Err(EngineError::UnknownProvider(other.to_string())),
        }
    }

    /// Model id selected for `role`, falling back to hunt-wide and default model.
    pub fn model_for_role(&self, role: ReviewRole) -> Option<&str> {
        let specific = match role {
            ReviewRole::Recon => self.models.recon.as_deref(),
            ReviewRole::HuntRepro => self
                .models
                .hunt_repro
                .as_deref()
                .or(self.models.hunt.as_deref()),
            ReviewRole::HuntStaticIdioms => self
                .models
                .hunt_static_idioms
                .as_deref()
                .or(self.models.hunt.as_deref()),
            ReviewRole::HuntTestGaps => self
                .models
                .hunt_test_gaps
                .as_deref()
                .or(self.models.hunt.as_deref()),
            ReviewRole::Validate => self.models.validate.as_deref(),
            ReviewRole::Draft => self.models.draft.as_deref(),
        };
        specific.or(self.model.as_deref())
    }

    /// Clone this config and apply the model selected for `role`.
    pub fn for_role(&self, role: ReviewRole) -> Self {
        let mut cfg = self.clone();
        if let Some(model) = self.model_for_role(role) {
            cfg.set_model_arg(model);
        }
        cfg
    }

    /// Value currently passed after `--model` or `-m`, if any.
    pub fn model_flag(&self) -> Option<&str> {
        self.args.windows(2).find_map(|pair| {
            if pair[0] == "--model" || pair[0] == "-m" {
                Some(pair[1].as_str())
            } else {
                None
            }
        })
    }

    fn set_model_arg(&mut self, model: &str) {
        let mut stripped = Vec::with_capacity(self.args.len());
        let mut skip_next = false;
        for arg in self.args.drain(..) {
            if skip_next {
                skip_next = false;
                continue;
            }
            if arg == "--model" || arg == "-m" {
                skip_next = true;
                continue;
            }
            stripped.push(arg);
        }

        if let Some(prompt_idx) = stripped
            .iter()
            .position(|arg| arg == "-p" || arg == "--single")
        {
            stripped.insert(prompt_idx, model.to_string());
            stripped.insert(prompt_idx, "--model".to_string());
        } else {
            stripped.push("--model".to_string());
            stripped.push(model.to_string());
        }
        self.args = stripped;
        self.model = Some(model.to_string());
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
        for name in ["claude", "opencode", "codex", "cursor-agent", "grok"] {
            let cfg = ProviderConfig::preset(name).expect("preset should exist");
            assert_eq!(cfg.name, name);
            assert!(!cfg.command.is_empty());
        }

        let err = ProviderConfig::preset("nonexistent").unwrap_err();
        assert!(matches!(err, EngineError::UnknownProvider(_)));
    }

    #[test]
    fn grok_preset_uses_headless_readonly_flags_and_prompt_arg() {
        let cfg = ProviderConfig::preset("grok").expect("grok preset");
        assert_eq!(cfg.command, "grok");
        assert!(
            cfg.args.contains(&"{prompt}".to_string()),
            "grok takes the prompt as a -p argument, not stdin: {:?}",
            cfg.args
        );
        assert!(cfg.args.windows(2).any(|pair| pair == ["-p", "{prompt}"]));
        assert!(cfg
            .args
            .windows(2)
            .any(|pair| pair == ["--output-format", "plain"]));
        assert!(cfg
            .args
            .windows(2)
            .any(|pair| pair == ["--permission-mode", "dontAsk"]));
        assert!(cfg
            .args
            .windows(2)
            .any(|pair| pair == ["--sandbox", "read-only"]));
        assert!(cfg.args.contains(&"--no-auto-update".to_string()));
        assert!(cfg.args.windows(2).any(|pair| pair == ["--allow", "Read"]));
        assert!(cfg.args.windows(2).any(|pair| pair == ["--allow", "Grep"]));
        assert!(
            !cfg.args
                .iter()
                .any(|arg| arg == "--always-approve" || arg == "--yolo"),
            "hunters must not auto-approve writes"
        );
    }

    #[test]
    fn grok_role_models_override_default_without_breaking_plain_configs() {
        let plain = ProvidersFile::from_toml_str(
            r#"
[providers.custom]
command = "my-agent"
args = ["--json"]
"#,
        )
        .expect("plain config");
        let custom = plain.resolve("custom").expect("custom");
        assert!(custom.model.is_none());
        assert_eq!(custom.for_role(ReviewRole::Validate).args, vec!["--json"]);

        let file = ProvidersFile::from_toml_str(
            r#"
[providers.grok]
command = "grok"
args = ["-p", "{prompt}", "--sandbox", "read-only"]
model = "grok-default"

[providers.grok.models]
recon = "grok-recon"
hunt = "grok-hunt"
hunt_repro = "grok-repro"
validate = "grok-validate"
draft = "grok-draft"
"#,
        )
        .expect("role model config");
        let cfg = file.resolve("grok").expect("grok");

        assert_eq!(
            cfg.for_role(ReviewRole::Recon).model_flag(),
            Some("grok-recon")
        );
        assert_eq!(
            cfg.for_role(ReviewRole::HuntRepro).model_flag(),
            Some("grok-repro")
        );
        assert_eq!(
            cfg.for_role(ReviewRole::HuntStaticIdioms).model_flag(),
            Some("grok-hunt")
        );
        assert_eq!(
            cfg.for_role(ReviewRole::HuntTestGaps).model_flag(),
            Some("grok-hunt")
        );
        assert_eq!(
            cfg.for_role(ReviewRole::Validate).model_flag(),
            Some("grok-validate")
        );
        assert_eq!(
            cfg.for_role(ReviewRole::Draft).model_flag(),
            Some("grok-draft")
        );

        let hunt = cfg.for_role(ReviewRole::HuntStaticIdioms);
        assert!(hunt
            .args
            .windows(2)
            .any(|pair| pair == ["--model", "grok-hunt"]));
        assert!(hunt
            .args
            .windows(2)
            .any(|pair| pair == ["--sandbox", "read-only"]));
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
