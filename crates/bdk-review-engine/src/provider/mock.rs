use crate::error::{EngineError, Result};
use crate::provider::AgentProvider;
use async_trait::async_trait;
use chrono::Utc;
use serde_json::json;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;

/// Scripted outcome for a [`MockProvider`] invocation.
#[derive(Debug, Clone)]
pub enum MockResponse {
    Output(String),
    Error(String),
    Timeout(u64),
}

#[derive(Debug, Default)]
struct MockState {
    fifo: VecDeque<MockResponse>,
    substring_rules: Vec<(String, VecDeque<MockResponse>)>,
    recorded_prompts: Vec<String>,
}

/// Deterministic mock [`AgentProvider`] for unit and integration tests.
///
/// Supports both FIFO queued responses and prompt-substring keyed responses, while
/// recording every received prompt.
#[derive(Debug)]
pub struct MockProvider {
    name: String,
    state: Mutex<MockState>,
}

impl MockProvider {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            state: Mutex::new(MockState::default()),
        }
    }

    pub fn with_response(self, response: impl Into<String>) -> Self {
        self.push_response(MockResponse::Output(response.into()));
        self
    }

    pub fn with_error(self, message: impl Into<String>) -> Self {
        self.push_response(MockResponse::Error(message.into()));
        self
    }

    pub fn with_timeout(self, timeout_secs: u64) -> Self {
        self.push_response(MockResponse::Timeout(timeout_secs));
        self
    }

    pub fn with_substring_response(
        self,
        needle: impl Into<String>,
        response: impl Into<String>,
    ) -> Self {
        self.push_substring_response(needle, MockResponse::Output(response.into()));
        self
    }

    pub fn with_substring_error(
        self,
        needle: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        self.push_substring_response(needle, MockResponse::Error(message.into()));
        self
    }

    pub fn push_response(&self, response: MockResponse) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.fifo.push_back(response);
    }

    pub fn push_substring_response(&self, needle: impl Into<String>, response: MockResponse) {
        let needle = needle.into();
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, queue)) = guard
            .substring_rules
            .iter_mut()
            .find(|(existing, _)| existing == &needle)
        {
            queue.push_back(response);
        } else {
            let mut queue = VecDeque::new();
            queue.push_back(response);
            guard.substring_rules.push((needle, queue));
        }
    }

    pub fn recorded_prompts(&self) -> Vec<String> {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.recorded_prompts.clone()
    }

    pub fn call_count(&self) -> usize {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.recorded_prompts.len()
    }
}

#[async_trait]
impl AgentProvider for MockProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn run_prompt(
        &self,
        prompt: &str,
        _cwd: &Path,
        log_path: Option<&Path>,
    ) -> Result<String> {
        let response = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.recorded_prompts.push(prompt.to_string());

            let matched = guard
                .substring_rules
                .iter_mut()
                .find(|(needle, queue)| prompt.contains(needle.as_str()) && !queue.is_empty())
                .and_then(|(_, queue)| queue.pop_front());

            matched.or_else(|| guard.fifo.pop_front())
        };

        if let Some(path) = log_path {
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = std::fs::create_dir_all(parent);
                }
            }
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                use std::io::Write;
                let event = json!({
                    "ts": Utc::now().to_rfc3339(),
                    "event": "mock_prompt",
                    "provider": self.name,
                    "prompt_len": prompt.len(),
                });
                let _ = writeln!(file, "{event}");
            }
        }

        match response {
            Some(MockResponse::Output(out)) => Ok(out),
            Some(MockResponse::Error(message)) => Err(EngineError::Provider {
                provider: self.name.clone(),
                message,
            }),
            Some(MockResponse::Timeout(timeout_secs)) => Err(EngineError::Timeout {
                provider: self.name.clone(),
                timeout_secs,
            }),
            None => Err(EngineError::Provider {
                provider: self.name.clone(),
                message: "no scripted mock response remaining".to_string(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn mock_provider_fifo_and_recording() {
        let dir = TempDir::new().expect("tempdir");
        let mock = MockProvider::new("test-mock")
            .with_response("first")
            .with_error("transient failure")
            .with_timeout(30);

        assert_eq!(mock.name(), "test-mock");
        assert_eq!(
            mock.run_prompt("p1", dir.path(), None)
                .await
                .expect("first"),
            "first"
        );
        assert!(matches!(
            mock.run_prompt("p2", dir.path(), None).await,
            Err(EngineError::Provider { .. })
        ));
        assert!(matches!(
            mock.run_prompt("p3", dir.path(), None).await,
            Err(EngineError::Timeout {
                timeout_secs: 30,
                ..
            })
        ));
        assert!(matches!(
            mock.run_prompt("p4", dir.path(), None).await,
            Err(EngineError::Provider { .. })
        ));
        assert_eq!(mock.recorded_prompts(), vec!["p1", "p2", "p3", "p4"]);
    }

    #[tokio::test]
    async fn mock_provider_matches_prompt_substring() {
        let dir = TempDir::new().expect("tempdir");
        let mock = MockProvider::new("sub-mock")
            .with_substring_response("hunt", "hunt-result-1")
            .with_substring_response("hunt", "hunt-result-2")
            .with_substring_response("validate", "validate-result")
            .with_response("fallback");

        assert_eq!(
            mock.run_prompt("stage: validate", dir.path(), None)
                .await
                .expect("validate"),
            "validate-result"
        );
        assert_eq!(
            mock.run_prompt("stage: hunt", dir.path(), None)
                .await
                .expect("hunt 1"),
            "hunt-result-1"
        );
        assert_eq!(
            mock.run_prompt("stage: hunt retry", dir.path(), None)
                .await
                .expect("hunt 2"),
            "hunt-result-2"
        );
        assert_eq!(
            mock.run_prompt("stage: draft", dir.path(), None)
                .await
                .expect("fallback"),
            "fallback"
        );
    }
}
