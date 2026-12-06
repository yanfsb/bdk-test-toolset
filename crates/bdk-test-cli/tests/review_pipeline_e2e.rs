use assert_cmd::Command;
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use tempfile::TempDir;

fn bdk_test_cmd() -> Command {
    assert_cmd::cargo::cargo_bin_cmd!("bdk-test")
}

fn parse_json_stdout(bytes: &[u8]) -> Value {
    let text = String::from_utf8(bytes.to_vec()).expect("utf8 stdout");
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("invalid JSON ({err}): {text}"))
}

#[test]
fn review_then_run_then_verify_passes_exit_gate_and_resumes_idempotently() {
    let tmp = TempDir::new().expect("tempdir");
    let repro_dir = tmp.path().join("reviews/bdk-tx-pr47");

    // 1. Scaffold repro
    bdk_test_cmd()
        .current_dir(tmp.path())
        .args(["new", "bdk-tx", "47", "--rust"])
        .assert()
        .success();

    // 2. Run full 4-stage review pipeline with built-in mock provider
    let review_out = bdk_test_cmd()
        .current_dir(tmp.path())
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "review",
            "bdk-tx",
            "47",
            "--provider",
            "mock",
            "--offline",
            "--format",
            "json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let review_json = parse_json_stdout(&review_out);
    assert_eq!(review_json["status"], "completed");
    assert_eq!(review_json["action"], "tack");
    assert_eq!(
        review_json["stages_executed"],
        serde_json::json!(["recon", "hunt", "validate", "draft"])
    );
    assert_eq!(review_json["stages_resumed"], serde_json::json!([]));

    // 3. Resume should skip all 4 stages cleanly
    let resume_out = bdk_test_cmd()
        .current_dir(tmp.path())
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "review",
            "bdk-tx",
            "47",
            "--provider",
            "mock",
            "--offline",
            "--resume",
            "--format",
            "json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let resume_json = parse_json_stdout(&resume_out);
    assert_eq!(resume_json["stages_executed"], serde_json::json!([]));
    assert_eq!(
        resume_json["stages_resumed"],
        serde_json::json!(["recon", "hunt", "validate", "draft"])
    );

    // 4. Run repro and verify exit gate passes on pipeline-generated notes
    let report_path = repro_dir.join(".bdk-test/run.json");
    bdk_test_cmd()
        .current_dir(tmp.path())
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "run",
            "--report",
            report_path.to_str().expect("utf8"),
        ])
        .assert()
        .success();

    let verify_out = bdk_test_cmd()
        .current_dir(tmp.path())
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "verify",
            "--require-run-report",
            "--format",
            "json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let verify_json = parse_json_stdout(&verify_out);
    assert_eq!(verify_json["status"], "passed");
    assert_eq!(verify_json["exit_code"], 0);
    assert_eq!(verify_json["ai_slop"], "low");
}

#[test]
fn review_with_toml_cli_provider_recovers_via_repair_turn_and_requests_changes() {
    let tmp = TempDir::new().expect("tempdir");
    let worktree = tmp.path().join("wt-bdk-tx");
    let repro_dir = tmp.path().join("repro-pr47");
    fs::create_dir_all(worktree.join("src")).expect("mkdir src");
    fs::create_dir_all(&repro_dir).expect("mkdir repro");

    // Target source file with 10 lines so file:line verification succeeds on lines 3-5.
    fs::write(
        worktree.join("src/selector.rs"),
        "fn line1() {}\nfn line2() {}\nfn line3() {}\nfn line4() {}\nfn line5() {}\n",
    )
    .expect("write src");

    // Scripted fake agent CLI that returns malformed JSON on the first hunt call,
    // triggering a repair turn, then returns a blocking finding with a suggestion.
    let marker_file = tmp.path().join("seen-first-call");
    let agent_script = tmp.path().join("fake-agent.sh");
    let script_body = format!(
        r#"#!/usr/bin/env bash
set -euo pipefail
prompt="$(cat)"
if [[ "$prompt" == *'"validated"'* ]]; then
  cat <<'EOF'
```json
{{
  "validated": [
    {{
      "finding_id": "F1",
      "verdict": "confirmed",
      "reason": "Verified directly in src/selector.rs:3-5."
    }}
  ]
}}
```
EOF
  exit 0
fi

if [[ "$prompt" == *"static-idioms"* ]]; then
  if [[ ! -f "{marker}" ]]; then
    touch "{marker}"
    echo "not valid json on first attempt"
    exit 0
  fi
  cat <<'EOF'
```json
{{
  "findings": [
    {{
      "id": "F1",
      "title": "Guard uses wrong feerate",
      "angle": "static-idioms",
      "severity": "blocking",
      "location": {{ "file": "src/selector.rs", "start_line": 3, "end_line": 5 }},
      "summary": "The guard checks change_policy instead of LowestFee's feerate.",
      "evidence": "Observed mismatch in src/selector.rs:3-5.",
      "introduced_by_pr": true,
      "suggestion": "fn line3_fixed() {{}}"
    }}
  ]
}}
```
EOF
  exit 0
fi

echo '```json'
echo '{{"findings": []}}'
echo '```'
"#,
        marker = marker_file.display()
    );
    fs::write(&agent_script, script_body).expect("write agent script");
    let mut perms = fs::metadata(&agent_script).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&agent_script, perms).expect("chmod");

    let provider_toml = tmp.path().join("providers.toml");
    fs::write(
        &provider_toml,
        format!(
            r#"[providers.fake]
command = "{cmd}"
args = []
timeout_secs = 30
max_repair_turns = 2
"#,
            cmd = agent_script.display()
        ),
    )
    .expect("write providers.toml");

    let out = bdk_test_cmd()
        .current_dir(tmp.path())
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "review",
            "bdk-tx",
            "47",
            "--provider",
            "fake",
            "--provider-config",
            provider_toml.to_str().expect("utf8"),
            "--worktree",
            worktree.to_str().expect("utf8"),
            "--offline",
            "--format",
            "json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let json = parse_json_stdout(&out);
    assert_eq!(json["status"], "completed");
    assert_eq!(json["action"], "request_changes");
    assert_eq!(json["findings_count"], 1);
    assert_eq!(json["validated_count"], 1);
    assert!(
        Path::new(&marker_file).exists(),
        "repair turn marker should exist"
    );

    let comments = fs::read_to_string(repro_dir.join("notes/pr-47-comments.md")).expect("comments");
    assert!(comments.contains("src/selector.rs"));
    assert!(comments.contains("3-5"));
    assert!(comments.contains("```suggestion"));
    assert!(comments.contains("fn line3_fixed() {}"));
}
