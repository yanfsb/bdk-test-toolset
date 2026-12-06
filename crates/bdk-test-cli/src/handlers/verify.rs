use crate::context::AppContext;
use crate::error::CliError;
use crate::handlers::AppCommand;
use crate::output::CommandOutput;
use async_trait::async_trait;
use bdk_review_engine::domain::AiSlop;
use clap::Args;
use regex::Regex;
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

#[derive(Debug, Args)]
pub struct VerifyCmd {
    /// Require `.bdk-test/run.json` to exist and represent a passing schema v2+ run.
    #[arg(long)]
    pub require_run_report: bool,
}

#[derive(Debug, Default)]
struct ManifestCheck {
    pr_number: Option<u64>,
    ai_slop: Option<AiSlop>,
}

#[async_trait]
impl AppCommand for VerifyCmd {
    async fn execute(&self, ctx: &AppContext) -> Result<CommandOutput, CliError> {
        if !ctx.repro_dir.is_dir() {
            return Err(CliError::ReproDirMissing {
                path: ctx.repro_dir.clone(),
            });
        }

        let mut errors = Vec::new();

        check_stray_root_files(&ctx.repro_dir, &mut errors);
        let manifest = check_manifest(&ctx.repro_dir, &mut errors);
        let notes_ai_slop = check_review_notes(&ctx.repro_dir, &manifest, &mut errors);
        check_run_report(&ctx.repro_dir, self.require_run_report, &mut errors);

        let effective_ai_slop = notes_ai_slop.or(manifest.ai_slop);
        let passed = errors.is_empty();
        let status = if passed { "passed" } else { "failed" };
        let exit_code = if passed { 0 } else { 1 };
        let text = render_verify_text(status, &errors, effective_ai_slop);

        let payload = json!({
            "schema_version": 1,
            "command": "verify",
            "status": status,
            "exit_code": exit_code,
            "errors": errors,
            "ai_slop": effective_ai_slop.map(|s| s.as_str()),
            "output": text,
        });

        Ok(CommandOutput::with_exit_code(text, payload, exit_code))
    }
}

fn check_stray_root_files(repro_dir: &Path, errors: &mut Vec<String>) {
    for stray in ["notes.md", "draft-comment.md"] {
        if repro_dir.join(stray).exists() {
            errors.push(format!(
                "stray root file '{stray}' found in {}; move notes into notes/pr-<N>-review.md or notes/pr-<N>-comments.md",
                repro_dir.display()
            ));
        }
    }
}

fn check_manifest(repro_dir: &Path, errors: &mut Vec<String>) -> ManifestCheck {
    let mut result = ManifestCheck::default();
    let manifest_path = repro_dir.join("bdk-test.json");
    if !manifest_path.is_file() {
        errors.push(format!(
            "missing manifest file: {}",
            manifest_path.display()
        ));
        return result;
    }

    let raw = match fs::read_to_string(&manifest_path) {
        Ok(content) => content,
        Err(err) => {
            errors.push(format!("failed to read bdk-test.json: {err}"));
            return result;
        }
    };

    let value: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(err) => {
            errors.push(format!("bdk-test.json is not valid JSON: {err}"));
            return result;
        }
    };

    let Some(obj) = value.as_object() else {
        errors.push("bdk-test.json must be a JSON object".to_string());
        return result;
    };

    match obj.get("repository").and_then(Value::as_str) {
        Some(repo) if !repo.trim().is_empty() => {}
        _ => errors.push("bdk-test.json must contain a non-empty string 'repository'".to_string()),
    }

    match obj.get("pr_number").and_then(Value::as_u64) {
        Some(pr) if pr > 0 => result.pr_number = Some(pr),
        _ => errors.push("bdk-test.json must contain a positive integer 'pr_number'".to_string()),
    }

    if let Some(ai_slop_val) = obj.get("ai_slop") {
        if !ai_slop_val.is_null() {
            match ai_slop_val.as_str().and_then(AiSlop::parse) {
                Some(parsed) => result.ai_slop = Some(parsed),
                None => errors.push(format!(
                    "bdk-test.json has invalid 'ai_slop' value {ai_slop_val}; expected one of: none, low, medium, high"
                )),
            }
        }
    }

    result
}

fn check_review_notes(
    repro_dir: &Path,
    manifest: &ManifestCheck,
    errors: &mut Vec<String>,
) -> Option<AiSlop> {
    let pr_number = manifest.pr_number?;

    let review_path = repro_dir
        .join("notes")
        .join(format!("pr-{pr_number}-review.md"));
    let comments_path = repro_dir
        .join("notes")
        .join(format!("pr-{pr_number}-comments.md"));

    let mut notes_ai_slop = None;

    if !review_path.is_file() {
        errors.push(format!(
            "missing review notes: notes/pr-{pr_number}-review.md"
        ));
    } else {
        match fs::read_to_string(&review_path) {
            Ok(content) if content.trim().is_empty() => {
                errors.push(format!(
                    "review notes file is empty: notes/pr-{pr_number}-review.md"
                ));
            }
            Ok(content) => {
                notes_ai_slop = extract_ai_slop(&content, errors);
                if let (Some(manifest_slop), Some(note_slop)) = (manifest.ai_slop, notes_ai_slop) {
                    if manifest_slop != note_slop {
                        errors.push(format!(
                            "ai_slop mismatch: bdk-test.json has '{manifest_slop}' but notes/pr-{pr_number}-review.md has '{note_slop}'"
                        ));
                    }
                }
                if !has_code_and_style_heading(&content) {
                    errors.push(format!(
                        "notes/pr-{pr_number}-review.md is missing required '## Code & style' heading"
                    ));
                }
            }
            Err(err) => {
                errors.push(format!(
                    "failed to read notes/pr-{pr_number}-review.md: {err}"
                ));
            }
        }
    }

    if !comments_path.is_file() {
        errors.push(format!(
            "missing candidate comments file: notes/pr-{pr_number}-comments.md"
        ));
    } else {
        match fs::read_to_string(&comments_path) {
            Ok(content) if content.trim().is_empty() => {
                errors.push(format!(
                    "candidate comments file is empty: notes/pr-{pr_number}-comments.md"
                ));
            }
            Ok(_) => {}
            Err(err) => {
                errors.push(format!(
                    "failed to read notes/pr-{pr_number}-comments.md: {err}"
                ));
            }
        }
    }

    notes_ai_slop
}

fn extract_ai_slop(content: &str, errors: &mut Vec<String>) -> Option<AiSlop> {
    let re = Regex::new(r"(?mi)^[-*\s]*AI\s+slop:\s*([^\r\n]+)").ok()?;
    let Some(caps) = re.captures(content) else {
        errors.push("review notes must include 'AI slop: none|low|medium|high'".to_string());
        return None;
    };

    let raw_value = caps.get(1).map(|m| m.as_str().trim()).unwrap_or_default();
    let token = raw_value
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_matches(|c: char| c == '`' || c == '*' || c == '.' || c == ',');

    match AiSlop::parse(token) {
        Some(parsed) => Some(parsed),
        None => {
            errors.push(format!(
                "invalid 'AI slop:' value '{raw_value}'; expected one of: none, low, medium, high"
            ));
            None
        }
    }
}

fn has_code_and_style_heading(content: &str) -> bool {
    Regex::new(r"(?mi)^##\s+code\s*&\s*style\b")
        .map(|re| re.is_match(content))
        .unwrap_or(false)
}

fn check_run_report(repro_dir: &Path, require_run_report: bool, errors: &mut Vec<String>) {
    let report_path = repro_dir.join(".bdk-test").join("run.json");
    if !report_path.exists() {
        if require_run_report {
            errors.push("required run report missing: .bdk-test/run.json".to_string());
        }
        return;
    }

    let raw = match fs::read_to_string(&report_path) {
        Ok(content) => content,
        Err(err) => {
            errors.push(format!("failed to read .bdk-test/run.json: {err}"));
            return;
        }
    };

    let value: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(err) => {
            errors.push(format!(".bdk-test/run.json is not valid JSON: {err}"));
            return;
        }
    };

    let schema_version = value
        .get("schema_version")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if schema_version < 2 {
        errors.push(format!(
            ".bdk-test/run.json schema_version must be >= 2 (found {schema_version})"
        ));
    }

    let status = value.get("status").and_then(Value::as_str).unwrap_or("");
    if status != "passed" {
        errors.push(format!(
            ".bdk-test/run.json status must be 'passed' (found '{status}')"
        ));
    }

    let exit_code = value.get("exit_code").and_then(Value::as_i64);
    if exit_code != Some(0) {
        errors.push(format!(
            ".bdk-test/run.json exit_code must be 0 (found {:?})",
            exit_code
        ));
    }
}

fn render_verify_text(status: &str, errors: &[String], ai_slop: Option<AiSlop>) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "bdk-test verify: {status}");
    if let Some(slop) = ai_slop {
        let _ = writeln!(out, "AI slop: {slop}");
    }
    if !errors.is_empty() {
        let _ = writeln!(out, "Errors:");
        for err in errors {
            let _ = writeln!(out, "  - {err}");
        }
    }
    out.trim_end().to_string()
}
