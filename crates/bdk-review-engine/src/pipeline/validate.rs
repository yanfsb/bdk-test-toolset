use crate::domain::{
    Finding, HuntOutput, ReconOutput, ValidateOutput, ValidatedFinding, ValidationVerdict,
};
use crate::error::Result;
use crate::provider::{self, AgentProvider};
use crate::verify;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Deserialize)]
struct ValidateAgentResponse {
    validated: Vec<AgentValidationItem>,
}

#[derive(Debug, Deserialize)]
struct AgentValidationItem {
    finding_id: String,
    verdict: ValidationVerdict,
    reason: String,
}

struct PendingValidation<'a> {
    index: usize,
    finding: &'a Finding,
    file_line_verified: bool,
    possible_related_issue: Option<&'a crate::domain::OpenIssue>,
}

/// Stage 3 (`validate` + `skip-reported`):
/// - Step A: skip findings matching open issues without spending an agent call.
/// - Step B: deterministically verify `file:line` references against the worktree.
/// - Step C: adversarially validate remaining findings via the agent provider, enforcing
///   that unverified `file:line` references are never emitted as `Confirmed`.
pub async fn run_validate(
    recon: &ReconOutput,
    hunt: &HuntOutput,
    provider: &dyn AgentProvider,
    pipeline_dir: &Path,
    max_repair_turns: usize,
) -> Result<ValidateOutput> {
    let mut slots: Vec<Option<ValidatedFinding>> = vec![None; hunt.findings.len()];
    let mut pending: Vec<PendingValidation<'_>> = Vec::new();

    // Step A (`skip-reported`) + Step B (deterministic `file:line` check).
    for (index, finding) in hunt.findings.iter().enumerate() {
        let possible_related_issue =
            match verify::classify_open_issue_match(finding, &recon.open_issues) {
                verify::OpenIssueMatch::Duplicate(issue) => {
                    slots[index] = Some(ValidatedFinding {
                        finding: finding.clone(),
                        verdict: ValidationVerdict::SkippedReported,
                        reason: format!(
                            "Matches existing open issue: {} ({})",
                            issue.title, issue.url
                        ),
                        matched_issue_url: Some(issue.url.clone()),
                        file_line_verified: false,
                    });
                    continue;
                }
                verify::OpenIssueMatch::Uncertain(issue) => Some(issue),
                verify::OpenIssueMatch::Distinct => None,
            };

        let file_line_verified = finding
            .location
            .as_ref()
            .is_some_and(|loc| verify::verify_file_line(&recon.target.worktree_path, loc).is_ok());

        pending.push(PendingValidation {
            index,
            finding,
            file_line_verified,
            possible_related_issue,
        });
    }

    // Step C: adversarial agent validation for remaining findings.
    if !pending.is_empty() {
        let schema = validate_output_schema();
        let prompt = build_validate_prompt(recon, &pending, &schema);
        let log_path = pipeline_dir.join("validate.jsonl");

        let response: ValidateAgentResponse = provider::run_structured(
            provider,
            &prompt,
            &schema,
            &recon.target.worktree_path,
            Some(&log_path),
            max_repair_turns,
        )
        .await?;

        let mut verdicts_by_id: HashMap<String, AgentValidationItem> = response
            .validated
            .into_iter()
            .map(|item| (item.finding_id.clone(), item))
            .collect();

        for item in pending {
            let (mut verdict, mut reason) = match verdicts_by_id.remove(&item.finding.id) {
                Some(agent_item) => (agent_item.verdict, agent_item.reason),
                None => (
                    ValidationVerdict::NeedsReview,
                    "Not addressed by validation agent".to_string(),
                ),
            };

            // Enforce: hallucinated or out-of-bounds file:line references are never Confirmed.
            if item.finding.location.is_some()
                && !item.file_line_verified
                && matches!(
                    verdict,
                    ValidationVerdict::Confirmed | ValidationVerdict::Downgraded
                )
            {
                verdict = ValidationVerdict::NeedsReview;
                if reason.is_empty() {
                    reason = "Downgraded: unverified file:line reference".to_string();
                } else {
                    reason.push_str("; downgraded: unverified file:line reference");
                }
            }

            slots[item.index] = Some(ValidatedFinding {
                finding: item.finding.clone(),
                verdict,
                reason,
                matched_issue_url: None,
                file_line_verified: item.file_line_verified,
            });
        }
    }

    let validated = slots.into_iter().flatten().collect();
    Ok(ValidateOutput { validated })
}

/// JSON Schema for the adversarial validation agent response: `{ "validated": [...] }`.
pub fn validate_output_schema() -> Value {
    json!({
        "type": "object",
        "required": ["validated"],
        "additionalProperties": false,
        "properties": {
            "validated": {
                "type": "array",
                "items": {
                    "type": "object",
                    "required": ["finding_id", "verdict", "reason"],
                    "properties": {
                        "finding_id": { "type": "string", "minLength": 1 },
                        "verdict": {
                            "enum": [
                                "confirmed",
                                "downgraded",
                                "likely_false_positive",
                                "needs_review",
                                "skipped_reported"
                            ]
                        },
                        "reason": { "type": "string" }
                    }
                }
            }
        }
    })
}

fn build_validate_prompt(
    recon: &ReconOutput,
    pending: &[PendingValidation<'_>],
    schema: &Value,
) -> String {
    let candidates: Vec<Value> = pending
        .iter()
        .map(|p| {
            json!({
                "finding": p.finding,
                "file_line_verified": p.file_line_verified,
                "possible_related_issue": p.possible_related_issue.map(|i| json!({
                    "number": i.number,
                    "title": i.title,
                    "url": i.url,
                })),
            })
        })
        .collect();

    let candidates_json =
        serde_json::to_string_pretty(&candidates).unwrap_or_else(|_| "[]".to_string());
    let schema_str = serde_json::to_string_pretty(schema).unwrap_or_else(|_| schema.to_string());

    let diff_summary = if recon.diff_summary.is_empty() {
        "(unavailable)".to_string()
    } else {
        recon.diff_summary.clone()
    };

    format!(
        "Stage: validate\n\
         PR: {pr_url}\n\
         Repository: {repo}\n\
         Diff Summary:\n{diff_summary}\n\n\
         Objective:\n\
         Adversarially verify each candidate finding below. Check whether the claim is factually \
         true, actually introduced by this PR, and properly scoped. If `file_line_verified` is \
         false on a finding with a `location`, do NOT mark it `confirmed` — use `needs_review` \
         or `likely_false_positive`.\n\n\
         Candidate Findings:\n```json\n{candidates_json}\n```\n\n\
         Output ONLY a valid JSON object inside a ```json ... ``` fenced block matching this schema:\n\
         ```json\n{schema_str}\n```",
        pr_url = recon.target.pr_url,
        repo = recon.target.repo.as_str(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{BdkRepo, FileLineRef, FindingSeverity, HuntAngle, OpenIssue, PrTarget};
    use crate::provider::mock::MockProvider;
    use tempfile::TempDir;

    fn sample_recon(worktree: &Path, open_issues: Vec<OpenIssue>) -> ReconOutput {
        ReconOutput {
            target: PrTarget {
                repo: BdkRepo::BdkWallet,
                pr_number: 611,
                pr_url: "https://github.com/bitcoindevkit/bdk_wallet/pull/611".to_string(),
                head_sha: "head123".to_string(),
                base_sha: "base123".to_string(),
                worktree_path: worktree.to_path_buf(),
                repro_dir: worktree.join("repro"),
            },
            pr_body: None,
            changed_files: vec!["src/lib.rs".to_string()],
            diff_summary: " src/lib.rs | 4 ++--".to_string(),
            existing_comments: vec![],
            open_issues,
            settled_claims: vec![],
            previous_audited_sha: None,
        }
    }

    fn make_finding(id: &str, title: &str, location: Option<FileLineRef>) -> Finding {
        Finding {
            id: id.to_string(),
            title: title.to_string(),
            angle: HuntAngle::Repro,
            severity: FindingSeverity::Blocking,
            location,
            summary: title.to_string(),
            evidence: "evidence".to_string(),
            introduced_by_pr: true,
            suggestion: None,
        }
    }

    #[tokio::test]
    async fn skip_reported_avoids_agent_call() {
        let dir = TempDir::new().expect("tempdir");
        let issue = OpenIssue {
            number: 42,
            title: "Balance calculation fails on coinbase outputs".to_string(),
            url: "https://github.com/bitcoindevkit/bdk_wallet/issues/42".to_string(),
            keywords: vec![],
        };
        let recon = sample_recon(dir.path(), vec![issue.clone()]);
        let hunt = HuntOutput {
            findings: vec![make_finding(
                "F1",
                "Balance calculation fails on coinbase outputs",
                None,
            )],
            duplicates_dropped: 0,
        };

        let provider = MockProvider::new("mock");
        let out = run_validate(&recon, &hunt, &provider, &dir.path().join("pipeline"), 1)
            .await
            .expect("validate should succeed");

        assert_eq!(provider.call_count(), 0);
        assert_eq!(out.validated.len(), 1);
        assert_eq!(out.validated[0].verdict, ValidationVerdict::SkippedReported);
        assert_eq!(out.validated[0].matched_issue_url, Some(issue.url));
    }

    #[tokio::test]
    async fn hallucinated_file_line_cannot_be_confirmed() {
        let dir = TempDir::new().expect("tempdir");
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).expect("mkdir");
        std::fs::write(src_dir.join("lib.rs"), "line1\nline2\nline3\n").expect("write");

        let recon = sample_recon(dir.path(), vec![]);
        let hunt = HuntOutput {
            findings: vec![
                make_finding(
                    "F_VALID",
                    "Real bug at valid line",
                    Some(FileLineRef {
                        file: "src/lib.rs".to_string(),
                        start_line: 1,
                        end_line: 2,
                    }),
                ),
                make_finding(
                    "F_HALLUCINATED",
                    "Bug at nonexistent line",
                    Some(FileLineRef {
                        file: "src/lib.rs".to_string(),
                        start_line: 99,
                        end_line: 105,
                    }),
                ),
            ],
            duplicates_dropped: 0,
        };

        let agent_reply = json!({
            "validated": [
                {
                    "finding_id": "F_VALID",
                    "verdict": "confirmed",
                    "reason": "Verified against source"
                },
                {
                    "finding_id": "F_HALLUCINATED",
                    "verdict": "confirmed",
                    "reason": "Agent erroneously confirmed"
                }
            ]
        });

        let provider =
            MockProvider::new("mock").with_response(format!("```json\n{agent_reply}\n```"));

        let out = run_validate(&recon, &hunt, &provider, &dir.path().join("pipeline"), 1)
            .await
            .expect("validate should succeed");

        assert_eq!(provider.call_count(), 1);
        assert_eq!(out.validated.len(), 2);

        assert_eq!(out.validated[0].finding.id, "F_VALID");
        assert_eq!(out.validated[0].verdict, ValidationVerdict::Confirmed);
        assert!(out.validated[0].file_line_verified);

        assert_eq!(out.validated[1].finding.id, "F_HALLUCINATED");
        assert_eq!(out.validated[1].verdict, ValidationVerdict::NeedsReview);
        assert!(!out.validated[1].file_line_verified);
        assert!(out.validated[1].reason.contains("unverified file:line"));
    }
}
