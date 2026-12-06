use crate::domain::{
    AiSlop, DraftOutput, FindingSeverity, HuntAngle, ReconOutput, ReviewAction, ValidateOutput,
    ValidatedFinding, ValidationVerdict,
};
use crate::error::{EngineError, Result};
use crate::feedback;
use std::fmt::Write as _;
use std::path::Path;

/// Calibrate the final review action from validated findings.
///
/// - `RequestChanges` ONLY when at least one finding is `Confirmed`, `introduced_by_pr`,
///   and `Blocking`.
/// - `Comment` when there is any `Confirmed`/`Downgraded` PR-introduced finding or any
///   `NeedsReview` item.
/// - `Tack` otherwise.
pub fn calibrate_action(validated: &[ValidatedFinding]) -> ReviewAction {
    let has_blocking_confirmed = validated.iter().any(|v| {
        v.verdict == ValidationVerdict::Confirmed
            && v.finding.introduced_by_pr
            && v.finding.severity == FindingSeverity::Blocking
    });
    if has_blocking_confirmed {
        return ReviewAction::RequestChanges;
    }

    let has_comment_worthy = validated.iter().any(|v| {
        v.verdict == ValidationVerdict::NeedsReview
            || (v.finding.introduced_by_pr
                && matches!(
                    v.verdict,
                    ValidationVerdict::Confirmed | ValidationVerdict::Downgraded
                ))
    });
    if has_comment_worthy {
        return ReviewAction::Comment;
    }

    ReviewAction::Tack
}

/// Render internal review evidence notes (`notes/pr-<N>-review.md`).
pub fn render_review_md(
    recon: &ReconOutput,
    validate: &ValidateOutput,
    action: ReviewAction,
    ai_slop: AiSlop,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# Review Notes: {} PR {}",
        recon.target.repo.as_str(),
        recon.target.pr_number
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "- PR: {}", recon.target.pr_url);
    let _ = writeln!(out, "- Base SHA: `{}`", recon.target.base_sha);
    let _ = writeln!(out, "- Head SHA: `{}`", recon.target.head_sha);
    let _ = writeln!(out, "- Action: {}", action_label(action));
    let _ = writeln!(out, "- AI slop: {}", ai_slop.as_str());
    let _ = writeln!(out);

    let _ = writeln!(out, "## AI-slop signal");
    let _ = writeln!(out);
    let _ = writeln!(out, "AI slop: {}", ai_slop.as_str());
    let _ = writeln!(out);

    let _ = writeln!(out, "## Code & style (BDK conventions)");
    let _ = writeln!(out);
    let style_findings: Vec<&ValidatedFinding> = validate
        .validated
        .iter()
        .filter(|v| {
            v.finding.angle == HuntAngle::StaticIdioms
                && !matches!(
                    v.verdict,
                    ValidationVerdict::LikelyFalsePositive | ValidationVerdict::SkippedReported
                )
        })
        .collect();
    if style_findings.is_empty() {
        let _ = writeln!(
            out,
            "- No validated Rust idiom or BDK style convention issues identified."
        );
    } else {
        for item in style_findings {
            let loc = format_location(&item.finding.location);
            let _ = writeln!(
                out,
                "- [{}] **{}** ({loc}): {}",
                severity_label(item.finding.severity),
                item.finding.title,
                item.finding.summary
            );
        }
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## Findings");
    let _ = writeln!(out);
    if validate.validated.is_empty() {
        let _ = writeln!(out, "No candidate findings reported.");
    } else {
        for item in &validate.validated {
            let f = &item.finding;
            let loc = format_location(&f.location);
            let _ = writeln!(
                out,
                "### {} — {} ({}, {})",
                f.id,
                f.title,
                severity_label(f.severity),
                f.angle.as_str()
            );
            let _ = writeln!(out, "- Location: {loc}");
            let _ = writeln!(out, "- Introduced by PR: {}", f.introduced_by_pr);
            let _ = writeln!(out, "- Summary: {}", f.summary);
            let _ = writeln!(out, "- Evidence: {}", f.evidence);
            let _ = writeln!(out);
        }
    }

    let _ = writeln!(out, "## Validation");
    let _ = writeln!(out);
    if validate.validated.is_empty() {
        let _ = writeln!(out, "No findings required validation.");
    } else {
        for item in &validate.validated {
            let _ = write!(
                out,
                "- `{}`: **{}** (file:line verified: {}) — {}",
                item.finding.id,
                verdict_label(item.verdict),
                item.file_line_verified,
                item.reason
            );
            if let Some(url) = &item.matched_issue_url {
                let _ = write!(out, " [related issue]({url})");
            }
            let _ = writeln!(out);
        }
    }

    out
}

/// Render candidate upstream review comments (`notes/pr-<N>-comments.md`).
///
/// Includes confirmed PR-introduced findings (with `start-end` line ranges and optional
/// `suggestion` blocks), while skipping `LikelyFalsePositive` and `SkippedReported` items.
pub fn render_comments_md(
    recon: &ReconOutput,
    validate: &ValidateOutput,
    action: ReviewAction,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Candidate Review Comments: {}", recon.target.pr_url);
    let _ = writeln!(out);
    let _ = writeln!(out, "Suggested action: **{}**", action_label(action));
    let _ = writeln!(out);

    let publishable: Vec<&ValidatedFinding> = validate
        .validated
        .iter()
        .filter(|v| {
            v.verdict == ValidationVerdict::Confirmed
                && v.finding.introduced_by_pr
                && !matches!(
                    v.verdict,
                    ValidationVerdict::LikelyFalsePositive | ValidationVerdict::SkippedReported
                )
        })
        .collect();

    if publishable.is_empty() {
        match action {
            ReviewAction::Tack => {
                let _ = writeln!(
                    out,
                    "tACK `{}` — reviewed {} and verified no blocking issues.",
                    recon.target.head_sha, recon.target.pr_url
                );
            }
            ReviewAction::Comment => {
                let _ = writeln!(
                    out,
                    "Reviewed {} (`{}`). No confirmed inline blockers; see review notes for follow-ups.",
                    recon.target.pr_url, recon.target.head_sha
                );
            }
            ReviewAction::RequestChanges => {
                let _ = writeln!(
                    out,
                    "Reviewed {} (`{}`). See review notes for blocking findings.",
                    recon.target.pr_url, recon.target.head_sha
                );
            }
        }
        return out;
    }

    for item in publishable {
        let f = &item.finding;
        if let Some(loc) = &f.location {
            let _ = writeln!(
                out,
                "### `{}` (lines {}-{})",
                loc.file, loc.start_line, loc.end_line
            );
        } else {
            let _ = writeln!(out, "### General: {}", f.title);
        }
        let _ = writeln!(out);
        let _ = writeln!(out, "{}", f.summary);
        if !f.evidence.trim().is_empty() {
            let _ = writeln!(out);
            let _ = writeln!(out, "{}", f.evidence);
        }
        if let Some(suggestion) = &f.suggestion {
            let trimmed = suggestion.trim();
            if !trimmed.is_empty() {
                let _ = writeln!(out);
                if looks_like_code_suggestion(trimmed) {
                    let _ = writeln!(out, "```suggestion");
                    let _ = writeln!(out, "{trimmed}");
                    let _ = writeln!(out, "```");
                } else {
                    let _ = writeln!(out, "Suggestion: {trimmed}");
                }
            }
        }
        let _ = writeln!(out);
    }

    out
}

/// Stage 4 (`draft`): render and persist review notes + candidate comments, update
/// `bdk-test.json` (`ai_slop`) when present, and record the audit in `FeedbackMemory`.
pub fn run_draft(
    recon: &ReconOutput,
    validate: &ValidateOutput,
    feedback_path: &Path,
    ai_slop: AiSlop,
) -> Result<DraftOutput> {
    let action = calibrate_action(&validate.validated);
    let notes_dir = recon.target.repro_dir.join("notes");
    std::fs::create_dir_all(&notes_dir).map_err(|source| EngineError::Io {
        path: notes_dir.clone(),
        source,
    })?;

    let review_md_path = notes_dir.join(format!("pr-{}-review.md", recon.target.pr_number));
    let comments_md_path = notes_dir.join(format!("pr-{}-comments.md", recon.target.pr_number));

    let review_md = render_review_md(recon, validate, action, ai_slop);
    let comments_md = render_comments_md(recon, validate, action);

    std::fs::write(&review_md_path, review_md).map_err(|source| EngineError::Io {
        path: review_md_path.clone(),
        source,
    })?;
    std::fs::write(&comments_md_path, comments_md).map_err(|source| EngineError::Io {
        path: comments_md_path.clone(),
        source,
    })?;

    update_manifest_ai_slop(&recon.target.repro_dir, ai_slop)?;

    let mut memory = feedback::load_feedback(feedback_path, recon.target.repo.as_str())?;
    feedback::record_audit(
        &mut memory,
        recon.target.pr_number,
        recon.target.head_sha.clone(),
        Vec::new(),
    );
    feedback::save_feedback(feedback_path, &memory)?;

    Ok(DraftOutput {
        action,
        ai_slop,
        review_md_path,
        comments_md_path,
    })
}

fn update_manifest_ai_slop(repro_dir: &Path, ai_slop: AiSlop) -> Result<()> {
    let manifest_path = repro_dir.join("bdk-test.json");
    if !manifest_path.exists() {
        return Ok(());
    }

    let raw = std::fs::read_to_string(&manifest_path).map_err(|source| EngineError::Io {
        path: manifest_path.clone(),
        source,
    })?;
    let mut value: serde_json::Value = serde_json::from_str(&raw)?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("ai_slop".to_string(), serde_json::to_value(ai_slop)?);
        let serialized = serde_json::to_string_pretty(&value)?;
        std::fs::write(&manifest_path, serialized).map_err(|source| EngineError::Io {
            path: manifest_path,
            source,
        })?;
    }

    Ok(())
}

fn format_location(loc: &Option<crate::domain::FileLineRef>) -> String {
    match loc {
        Some(l) => format!("`{}:{}-{}`", l.file, l.start_line, l.end_line),
        None => "general".to_string(),
    }
}

fn action_label(action: ReviewAction) -> &'static str {
    match action {
        ReviewAction::Tack => "tACK",
        ReviewAction::Comment => "Comment",
        ReviewAction::RequestChanges => "Request changes",
    }
}

fn severity_label(severity: FindingSeverity) -> &'static str {
    match severity {
        FindingSeverity::Blocking => "blocking",
        FindingSeverity::NonBlocking => "non-blocking",
        FindingSeverity::Informative => "informative",
    }
}

fn looks_like_code_suggestion(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return false;
    }

    // Explicit code syntax markers strongly indicate drop-in replacement code.
    let code_tokens = [
        ";", "{", "}", "::", "->", "=>", "#[", "let ", "fn ", "pub ", "const ", "match ", "if ",
        "for ", "while ", "return ", "use ", "struct ", "enum ", "impl ", "//",
    ];
    let has_code_syntax = code_tokens.iter().any(|tok| trimmed.contains(tok))
        || (trimmed.contains('(') && trimmed.contains(')'))
        || trimmed.contains(" = ");

    if !has_code_syntax {
        return false;
    }

    // Single-line English sentences ending with a period and no semicolons/braces/calls
    // are prose recommendations, not drop-in code.
    if !trimmed.contains('\n')
        && trimmed.ends_with('.')
        && !trimmed.contains(';')
        && !trimmed.contains('{')
        && !trimmed.contains('}')
        && !trimmed.contains("::")
        && !trimmed.contains('(')
    {
        return false;
    }

    true
}

fn verdict_label(verdict: ValidationVerdict) -> &'static str {
    match verdict {
        ValidationVerdict::Confirmed => "confirmed",
        ValidationVerdict::Downgraded => "downgraded",
        ValidationVerdict::LikelyFalsePositive => "likely_false_positive",
        ValidationVerdict::NeedsReview => "needs_review",
        ValidationVerdict::SkippedReported => "skipped_reported",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{BdkRepo, FileLineRef, Finding, PrTarget, ReproManifest};
    use tempfile::TempDir;

    fn make_validated(
        id: &str,
        severity: FindingSeverity,
        verdict: ValidationVerdict,
        introduced_by_pr: bool,
        suggestion: Option<&str>,
    ) -> ValidatedFinding {
        ValidatedFinding {
            finding: Finding {
                id: id.to_string(),
                title: format!("Finding {id}"),
                angle: HuntAngle::StaticIdioms,
                severity,
                location: Some(FileLineRef {
                    file: "src/wallet.rs".to_string(),
                    start_line: 10,
                    end_line: 14,
                }),
                summary: format!("Summary for {id}"),
                evidence: format!("Evidence for {id}"),
                introduced_by_pr,
                suggestion: suggestion.map(ToOwned::to_owned),
            },
            verdict,
            reason: "Checked".to_string(),
            matched_issue_url: None,
            file_line_verified: true,
        }
    }

    fn sample_recon(repro_dir: &Path) -> ReconOutput {
        ReconOutput {
            target: PrTarget {
                repo: BdkRepo::BdkWallet,
                pr_number: 611,
                pr_url: "https://github.com/bitcoindevkit/bdk_wallet/pull/611".to_string(),
                head_sha: "abc1234".to_string(),
                base_sha: "def5678".to_string(),
                worktree_path: repro_dir.to_path_buf(),
                repro_dir: repro_dir.to_path_buf(),
            },
            pr_body: None,
            changed_files: vec!["src/wallet.rs".to_string()],
            diff_summary: " src/wallet.rs | 10 +++++-----".to_string(),
            existing_comments: vec![],
            open_issues: vec![],
            settled_claims: vec![],
            previous_audited_sha: None,
        }
    }

    #[test]
    fn prose_suggestion_is_not_wrapped_in_github_suggestion_fence() {
        assert!(!looks_like_code_suggestion(
            "Add a shorter witness or scriptSig case and assert the expected replacement fee."
        ));
        assert!(looks_like_code_suggestion(
            "let weight = txin.segwit_weight() - bitcoin::TxIn::default().segwit_weight();"
        ));
        assert!(looks_like_code_suggestion(
            "if weight > max_weight {\n    return Err(Error::TooHeavy);\n}"
        ));
    }

    #[test]
    fn calibrate_action_enforces_strict_rules() {
        assert_eq!(calibrate_action(&[]), ReviewAction::Tack);

        // Pre-existing blocking bug does NOT trigger RequestChanges.
        let preexisting = vec![make_validated(
            "F1",
            FindingSeverity::Blocking,
            ValidationVerdict::Confirmed,
            false,
            None,
        )];
        assert_eq!(calibrate_action(&preexisting), ReviewAction::Tack);

        // False positive / skipped reported -> Tack.
        let fp = vec![
            make_validated(
                "F2",
                FindingSeverity::Blocking,
                ValidationVerdict::LikelyFalsePositive,
                true,
                None,
            ),
            make_validated(
                "F3",
                FindingSeverity::Blocking,
                ValidationVerdict::SkippedReported,
                true,
                None,
            ),
        ];
        assert_eq!(calibrate_action(&fp), ReviewAction::Tack);

        // Non-blocking confirmed PR-introduced -> Comment.
        let nb = vec![make_validated(
            "F4",
            FindingSeverity::NonBlocking,
            ValidationVerdict::Confirmed,
            true,
            None,
        )];
        assert_eq!(calibrate_action(&nb), ReviewAction::Comment);

        // NeedsReview -> Comment.
        let nr = vec![make_validated(
            "F5",
            FindingSeverity::Blocking,
            ValidationVerdict::NeedsReview,
            true,
            None,
        )];
        assert_eq!(calibrate_action(&nr), ReviewAction::Comment);

        // Confirmed + PR-introduced + Blocking -> RequestChanges.
        let blocking = vec![make_validated(
            "F6",
            FindingSeverity::Blocking,
            ValidationVerdict::Confirmed,
            true,
            None,
        )];
        assert_eq!(calibrate_action(&blocking), ReviewAction::RequestChanges);
    }

    #[test]
    fn render_comments_includes_suggestion_only_when_present_and_skips_fp() {
        let dir = TempDir::new().expect("tempdir");
        let recon = sample_recon(dir.path());
        let validate = ValidateOutput {
            validated: vec![
                make_validated(
                    "F1",
                    FindingSeverity::Blocking,
                    ValidationVerdict::Confirmed,
                    true,
                    Some("let x = a.checked_add(b)?;"),
                ),
                make_validated(
                    "F2",
                    FindingSeverity::NonBlocking,
                    ValidationVerdict::Confirmed,
                    true,
                    None,
                ),
                make_validated(
                    "F3",
                    FindingSeverity::Blocking,
                    ValidationVerdict::LikelyFalsePositive,
                    true,
                    Some("should not appear"),
                ),
                make_validated(
                    "F4",
                    FindingSeverity::Blocking,
                    ValidationVerdict::SkippedReported,
                    true,
                    Some("also should not appear"),
                ),
            ],
        };

        let md = render_comments_md(&recon, &validate, ReviewAction::RequestChanges);
        assert!(md.contains("lines 10-14"));
        assert!(md.contains("```suggestion\nlet x = a.checked_add(b)?;\n```"));
        assert!(md.contains("Summary for F2"));
        assert!(!md.contains("Summary for F3"));
        assert!(!md.contains("Summary for F4"));
        assert_eq!(md.matches("```suggestion").count(), 1);
    }

    #[test]
    fn run_draft_writes_notes_updates_manifest_and_feedback() {
        let dir = TempDir::new().expect("tempdir");
        let repro_dir = dir.path().join("repro");
        std::fs::create_dir_all(&repro_dir).expect("mkdir");

        let manifest = ReproManifest {
            schema_version: 1,
            repository: "bdk_wallet".to_string(),
            pr_number: 611,
            pr_url: "https://github.com/bitcoindevkit/bdk_wallet/pull/611".to_string(),
            wallet_name: None,
            ai_slop: None,
        };
        std::fs::write(
            repro_dir.join("bdk-test.json"),
            serde_json::to_string_pretty(&manifest).expect("serialize"),
        )
        .expect("write manifest");

        let recon = sample_recon(&repro_dir);
        let validate = ValidateOutput {
            validated: vec![make_validated(
                "F1",
                FindingSeverity::NonBlocking,
                ValidationVerdict::Confirmed,
                true,
                None,
            )],
        };
        let feedback_path = dir.path().join("feedback/bdk_wallet.json");

        let draft = run_draft(&recon, &validate, &feedback_path, AiSlop::Low)
            .expect("draft should succeed");

        assert_eq!(draft.action, ReviewAction::Comment);
        assert_eq!(draft.ai_slop, AiSlop::Low);
        assert!(draft.review_md_path.exists());
        assert!(draft.comments_md_path.exists());

        let review_content = std::fs::read_to_string(&draft.review_md_path).expect("read review");
        assert!(review_content.contains("AI slop: low"));
        assert!(review_content.contains("## Code & style (BDK conventions)"));
        assert!(review_content.contains("## Findings"));
        assert!(review_content.contains("## Validation"));
        assert!(review_content.contains("https://github.com/bitcoindevkit/bdk_wallet/pull/611"));

        let updated_manifest: ReproManifest = serde_json::from_str(
            &std::fs::read_to_string(repro_dir.join("bdk-test.json")).expect("read manifest"),
        )
        .expect("parse manifest");
        assert_eq!(updated_manifest.ai_slop, Some(AiSlop::Low));

        let mem = feedback::load_feedback(&feedback_path, "bdk_wallet").expect("load feedback");
        assert_eq!(
            mem.last_audited_commits.get(&611).map(String::as_str),
            Some("abc1234")
        );
    }
}
