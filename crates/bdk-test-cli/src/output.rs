use crate::error::CliError;
use clap::ValueEnum;
use serde_json::Value;

/// Supported CLI output formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum OutputFormat {
    #[default]
    Text,
    Json,
}

/// Trait for rendering structured command outputs in text or JSON.
pub trait FormatOutput {
    fn render_text(&self) -> String;
    fn render_json(&self) -> Result<Value, CliError>;

    fn format(&self, format: OutputFormat) -> Result<String, CliError> {
        match format {
            OutputFormat::Text => Ok(self.render_text()),
            OutputFormat::Json => {
                let value = self.render_json()?;
                Ok(serde_json::to_string_pretty(&value)?)
            }
        }
    }
}

/// Unified command result carrying text output, JSON payload, and process exit code.
#[derive(Debug, Clone)]
pub struct CommandOutput {
    pub text: String,
    pub json: Value,
    pub exit_code: i32,
}

impl CommandOutput {
    pub fn ok(text: impl Into<String>, json: Value) -> Self {
        Self {
            text: text.into(),
            json,
            exit_code: 0,
        }
    }

    pub fn with_exit_code(text: impl Into<String>, json: Value, exit_code: i32) -> Self {
        Self {
            text: text.into(),
            json,
            exit_code,
        }
    }
}

impl FormatOutput for CommandOutput {
    fn render_text(&self) -> String {
        self.text.clone()
    }

    fn render_json(&self) -> Result<Value, CliError> {
        Ok(self.json.clone())
    }
}
