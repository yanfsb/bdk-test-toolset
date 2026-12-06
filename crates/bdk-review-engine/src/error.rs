use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("I/O error at {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("JSON serialization/deserialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("TOML parse error: {0}")]
    Toml(#[from] toml::de::Error),

    #[error("JSON schema validation failed: {0}")]
    SchemaValidation(String),

    #[error("no valid JSON block found in agent output")]
    MissingJsonBlock,

    #[error("agent provider '{provider}' failed: {message}")]
    Provider { provider: String, message: String },

    #[error("agent provider '{provider}' timed out after {timeout_secs}s")]
    Timeout { provider: String, timeout_secs: u64 },

    #[error("unknown provider preset '{0}'")]
    UnknownProvider(String),

    #[error("invalid file:line reference: {0}")]
    InvalidFileLine(String),

    #[error("pipeline stage '{stage}' failed: {message}")]
    StageFailed { stage: String, message: String },

    #[error("command '{cmd}' failed with exit code {code:?}: {stderr}")]
    CommandFailed {
        cmd: String,
        code: Option<i32>,
        stderr: String,
    },
}

pub type Result<T> = std::result::Result<T, EngineError>;
