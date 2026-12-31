use crate::domain::{Finding, HuntAngle, HuntOutput, ReconOutput};
use crate::error::{EngineError, Result};
use crate::provider::{self, AgentProvider};
use crate::verify;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Deserialize)]
struct HuntAngleResponse {
    findings: Vec<Finding>,
}

/// Per-angle hunt providers. Each hunter may use a different model.
#[derive(Clone)]
pub struct HuntProviders {
    pub repro: Arc<dyn AgentProvider>,
    pub static_idioms: Arc<dyn AgentProvider>,
    pub test_gaps: Arc<dyn AgentProvider>,
}

impl HuntProviders {
    pub fn uniform(provider: Arc<dyn AgentProvider>) -> Self {
        Self {
            repro: Arc::clone(&provider),
            static_idioms: Arc::clone(&provider),
            test_gaps: provider,
        }
    }
}

/// Stage 2 (`hunt`): run all three narrow hunt angles concurrently and deduplicate findings.
pub async fn run_hunt(
    recon: &ReconOutput,
    provider: Arc<dyn AgentProvider>,
    pipeline_dir: &Path,
    max_repair_turns: usize,
) -> Result<HuntOutput> {
    run_hunt_with_providers(
        recon,
        HuntProviders::uniform(provider),
        pipeline_dir,
        max_repair_turns,
    )
    .await
}

/// Stage 2 (`hunt`) with a distinct provider for each hunt angle.
pub async fn run_hunt_with_providers(
    recon: &ReconOutput,
    providers: HuntProviders,
    pipeline_dir: &Path,
    max_repair_turns: usize,
) -> Result<HuntOutput> {
    let repro_task = spawn_angle(
        recon.clone(),
        HuntAngle::Repro,
        providers.repro,
        pipeline_dir.to_path_buf(),
        max_repair_turns,
    );
    let static_task = spawn_angle(
        recon.clone(),
        HuntAngle::StaticIdioms,
        providers.static_idioms,
        pipeline_dir.to_path_buf(),
        max_repair_turns,
    );
    let tests_task = spawn_angle(
        recon.clone(),
        HuntAngle::TestGaps,
        providers.test_gaps,
        pipeline_dir.to_path_buf(),
        max_repair_turns,
    );

    let (repro_findings, static_findings, test_findings) =
        tokio::try_join!(repro_task, static_task, tests_task)?;

    let mut all_findings =
        Vec::with_capacity(repro_findings.len() + static_findings.len() + test_findings.len());
    all_findings.extend(repro_findings);
    all_findings.extend(static_findings);
    all_findings.extend(test_findings);

    let (findings, duplicates_dropped) = verify::dedupe_findings(all_findings);
    Ok(HuntOutput {
        findings,
        duplicates_dropped,
    })
}

async fn spawn_angle(
    recon: ReconOutput,
    angle: HuntAngle,
    provider: Arc<dyn AgentProvider>,
    pipeline_dir: std::path::PathBuf,
    max_repair_turns: usize,
) -> Result<Vec<Finding>> {
    let handle = tokio::spawn(async move {
        run_single_angle(
            &recon,
            angle,
            provider.as_ref(),
            &pipeline_dir,
            max_repair_turns,
        )
        .await
    });

    handle.await.map_err(|err| EngineError::StageFailed {
        stage: format!("hunt:{}", angle.as_str()),
        message: format!("task join error: {err}"),
    })?
}

async fn run_single_angle(
    recon: &ReconOutput,
    angle: HuntAngle,
    provider: &dyn AgentProvider,
    pipeline_dir: &Path,
    max_repair_turns: usize,
) -> Result<Vec<Finding>> {
    let schema = hunt_output_schema();
    let prompt = build_hunt_prompt(recon, angle, &schema);
    let log_path = pipeline_dir.join(format!("hunt-{}.jsonl", angle.as_str()));

    let response: HuntAngleResponse = provider::run_structured(
        provider,
        &prompt,
        &schema,
        &recon.target.worktree_path,
        Some(&log_path),
        max_repair_turns,
    )
    .await?;

    Ok(response.findings)
}

/// JSON Schema for a single hunt angle response: `{ "findings": [Finding] }`.
pub fn hunt_output_schema() -> Value {
    json!({
        "type": "object",
        "required": ["findings"],
        "additionalProperties": false,
        "properties": {
            "findings": {
                "type": "array",
                "items": {
                    "type": "object",
                    "required": [
                        "id",
                        "title",
                        "angle",
                        "severity",
                        "location",
                        "summary",
                        "evidence",
                        "introduced_by_pr"
                    ],
                    "properties": {
                        "id": { "type": "string", "minLength": 1 },
                        "title": { "type": "string", "minLength": 1 },
                        "angle": { "enum": ["repro", "static-idioms", "test-gaps"] },
                        "severity": { "enum": ["blocking", "nonblocking", "informative"] },
                        "location": {
                            "oneOf": [
                                { "type": "null" },
                                {
                                    "type": "object",
                                    "required": ["file", "start_line", "end_line"],
                                    "properties": {
                                        "file": { "type": "string", "minLength": 1 },
                                        "start_line": { "type": "integer", "minimum": 1 },
                                        "end_line": { "type": "integer", "minimum": 1 }
                                    }
                                }
                            ]
                        },
                        "summary": { "type": "string" },
                        "evidence": { "type": "string" },
                        "introduced_by_pr": { "type": "boolean" },
                        "suggestion": {
                            "oneOf": [
                                { "type": "null" },
                                { "type": "string" }
                            ]
                        }
                    }
                }
            }
        }
    })
}

fn build_hunt_prompt(recon: &ReconOutput, angle: HuntAngle, schema: &Value) -> String {
    let angle_focus = match angle {
        HuntAngle::Repro => {
            "Focus strictly on behavioral bugs, regressions, edge cases, consensus/wallet safety, \
             and reproducible failure modes introduced by this PR."
        }
        HuntAngle::StaticIdioms => {
            "Focus strictly on Rust idioms, error handling (avoiding production unwrap/expect), \
             API ergonomics, clippy hazards, and BDK code conventions in this PR."
        }
        HuntAngle::TestGaps => {
            "Focus strictly on missing unit/property/integration tests, non-deterministic tests, \
             and untested edge cases introduced or modified by this PR."
        }
    };

    let changed_files = if recon.changed_files.is_empty() {
        "(none reported)".to_string()
    } else {
        recon
            .changed_files
            .iter()
            .map(|f| format!("- {f}"))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let diff_summary = if recon.diff_summary.is_empty() {
        "(unavailable)".to_string()
    } else {
        recon.diff_summary.clone()
    };

    let prev_sha = recon
        .previous_audited_sha
        .as_deref()
        .unwrap_or("(first audit)");

    let settled = if recon.settled_claims.is_empty() {
        "(none)".to_string()
    } else {
        recon
            .settled_claims
            .iter()
            .map(|c| format!("- {} (resolution: {})", c.claim, c.resolution))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let pr_body = recon
        .pr_body
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            if s.len() > 4000 {
                format!("{}...(truncated)", &s[..4000])
            } else {
                s.to_string()
            }
        })
        .unwrap_or_else(|| "(none)".to_string());

    let schema_str = serde_json::to_string_pretty(schema).unwrap_or_else(|_| schema.to_string());

    format!(
        "Stage: hunt\n\
         Hunt Angle: {angle_name}\n\
         PR: {pr_url}\n\
         Repository: {repo}\n\
         Base SHA: {base_sha}\n\
         Head SHA: {head_sha}\n\
         Previous Audited SHA: {prev_sha}\n\n\
         Constraints:\n\
         - Read-only audit: do NOT modify any files in the worktree.\n\
         - Populate `suggestion` ONLY with literal drop-in replacement code for `location.start_line..=location.end_line`; use `null` for prose recommendations.\n\n\
         Objective:\n{angle_focus}\n\n\
         PR Description (including author notes/questions):\n{pr_body}\n\n\
         Changed Files:\n{changed_files}\n\n\
         Diff Summary:\n{diff_summary}\n\n\
         Settled Claims (SKIP these, do not re-report):\n{settled}\n\n\
         Output ONLY a valid JSON object inside a ```json ... ``` fenced block matching this schema:\n\
         ```json\n{schema_str}\n```",
        angle_name = angle.as_str(),
        pr_url = recon.target.pr_url,
        repo = recon.target.repo.as_str(),
        base_sha = recon.target.base_sha,
        head_sha = recon.target.head_sha,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{BdkRepo, FileLineRef, FindingSeverity, PrTarget};
    use crate::provider::mock::MockProvider;
    use tempfile::TempDir;

    fn sample_recon(worktree: &Path, repro: &Path) -> ReconOutput {
        ReconOutput {
            target: PrTarget {
                repo: BdkRepo::BdkWallet,
                pr_number: 611,
                pr_url: "https://github.com/bitcoindevkit/bdk_wallet/pull/611".to_string(),
                head_sha: "head123".to_string(),
                base_sha: "base123".to_string(),
                worktree_path: worktree.to_path_buf(),
                repro_dir: repro.to_path_buf(),
            },
            pr_body: Some("Notes to reviewers: please check edge cases.".to_string()),
            changed_files: vec!["src/wallet.rs".to_string()],
            diff_summary: " src/wallet.rs | 12 ++++++------".to_string(),
            existing_comments: vec![],
            open_issues: vec![],
            settled_claims: vec![],
            previous_audited_sha: Some("prev000".to_string()),
        }
    }

    #[tokio::test]
    async fn run_hunt_runs_all_three_angles_and_dedupes() {
        let dir = TempDir::new().expect("tempdir");
        let recon = sample_recon(dir.path(), &dir.path().join("repro"));
        let pipeline_dir = dir.path().join("pipeline");

        let repro_finding = json!({
            "findings": [{
                "id": "R1",
                "title": "Unchecked overflow in fee calculation",
                "angle": "repro",
                "severity": "blocking",
                "location": { "file": "src/wallet.rs", "start_line": 10, "end_line": 12 },
                "summary": "Fee calculation can overflow",
                "evidence": "u64 addition without checked_add",
                "introduced_by_pr": true,
                "suggestion": null
            }]
        });

        let static_finding = json!({
            "findings": [{
                "id": "S1",
                "title": "Duplicate line finding",
                "angle": "static-idioms",
                "severity": "nonblocking",
                "location": { "file": "src/wallet.rs", "start_line": 10, "end_line": 11 },
                "summary": "Same line as R1",
                "evidence": "line 10",
                "introduced_by_pr": true,
                "suggestion": null
            }]
        });

        let test_finding = json!({
            "findings": [{
                "id": "T1",
                "title": "Missing regression test for zero fee",
                "angle": "test-gaps",
                "severity": "informative",
                "location": null,
                "summary": "Add unit test for zero fee",
                "evidence": "no test covers 0 sat/vB",
                "introduced_by_pr": true,
                "suggestion": null
            }]
        });

        let provider = Arc::new(
            MockProvider::new("mock")
                .with_substring_response(
                    "Hunt Angle: repro",
                    format!("```json\n{repro_finding}\n```"),
                )
                .with_substring_response(
                    "Hunt Angle: static-idioms",
                    format!("```json\n{static_finding}\n```"),
                )
                .with_substring_response(
                    "Hunt Angle: test-gaps",
                    format!("```json\n{test_finding}\n```"),
                ),
        );

        let out = run_hunt(
            &recon,
            Arc::clone(&provider) as Arc<dyn AgentProvider>,
            &pipeline_dir,
            1,
        )
        .await
        .expect("hunt should succeed");

        assert_eq!(provider.call_count(), 3);
        assert_eq!(out.findings.len(), 2);
        assert_eq!(out.duplicates_dropped, 1);
        assert_eq!(out.findings[0].severity, FindingSeverity::Blocking);
        assert_eq!(
            out.findings[0].location,
            Some(FileLineRef {
                file: "src/wallet.rs".to_string(),
                start_line: 10,
                end_line: 12
            })
        );

        assert!(pipeline_dir.join("hunt-repro.jsonl").exists());
        assert!(pipeline_dir.join("hunt-static-idioms.jsonl").exists());
        assert!(pipeline_dir.join("hunt-test-gaps.jsonl").exists());
    }
}
