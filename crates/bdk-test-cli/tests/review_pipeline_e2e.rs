use assert_cmd::Command;
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;
use tempfile::TempDir;

fn bdk_test_cmd() -> Command {
    assert_cmd::cargo::cargo_bin_cmd!("bdk-test")
}

fn parse_json_stdout(bytes: &[u8]) -> Value {
    let text = String::from_utf8(bytes.to_vec()).expect("utf8 stdout");
    serde_json::from_str(&text).unwrap_or_else(|err| panic!("invalid JSON ({err}): {text}"))
}

fn workspace_head() -> (PathBuf, String) {
    let worktree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = StdCommand::new("git")
        .arg("-C")
        .arg(&worktree)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("read workspace HEAD");
    assert!(output.status.success(), "git rev-parse HEAD failed");
    let head = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (worktree, head)
}

#[test]
fn review_then_run_then_verify_passes_exit_gate_and_resumes_idempotently() {
    let tmp = TempDir::new().expect("tempdir");
    let repro_dir = tmp.path().join("reviews/bdk-tx-pr47");
    let (worktree, base_sha) = workspace_head();

    // 1. Scaffold repro
    bdk_test_cmd()
        .current_dir(tmp.path())
        .args(["new", "bdk-tx", "47"])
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
            "--worktree",
            worktree.to_str().expect("utf8"),
            "--base-sha",
            &base_sha,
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
            "--worktree",
            worktree.to_str().expect("utf8"),
            "--base-sha",
            &base_sha,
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

    // 4. Replace the intentional scaffold TODO with a test body for the CLI run test.
    fs::write(
        repro_dir.join("rust-repro/src/main.rs"),
        "#[test]\nfn repro_runs_under_the_cli() { assert_eq!(2 + 2, 4); }\n",
    )
    .expect("replace scaffold test");

    // 5. Run repro and verify exit gate passes on pipeline-generated notes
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
    let run_git = |args: &[&str]| {
        let output = StdCommand::new("git")
            .current_dir(&worktree)
            .args(args)
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    };
    run_git(&["init"]);
    run_git(&["config", "user.email", "test@example.com"]);
    run_git(&["config", "user.name", "Test User"]);

    // Target source file with 10 lines so file:line verification succeeds on lines 3-5.
    fs::write(
        worktree.join("src/selector.rs"),
        "fn line1() {}\nfn line2() {}\nfn line3() {}\nfn line4() {}\nfn line5() {}\n",
    )
    .expect("write src");
    run_git(&["add", "src/selector.rs"]);
    run_git(&["commit", "--no-gpg-sign", "-m", "add test source"]);
    let base_sha = run_git(&["rev-parse", "HEAD"]);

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
            "--base-sha",
            &base_sha,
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

#[test]
fn review_uses_the_pr_merge_base_and_invalidates_resume_when_base_changes() {
    let tmp = TempDir::new().expect("tempdir");
    let repo = tmp.path().join("wallet");
    let repro_dir = tmp.path().join("repro");
    let fake_bin = tmp.path().join("bin");
    fs::create_dir_all(&repo).expect("mkdir repo");
    fs::create_dir_all(&repro_dir).expect("mkdir repro");
    fs::create_dir_all(&fake_bin).expect("mkdir bin");

    let run_git = |args: &[&str]| {
        let output = StdCommand::new("git")
            .current_dir(&repo)
            .args(args)
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    };

    run_git(&["init"]);
    run_git(&["config", "user.email", "test@example.com"]);
    run_git(&["config", "user.name", "Test User"]);
    run_git(&["branch", "-M", "main"]);
    fs::write(repo.join("base.txt"), "base\n").expect("write base");
    run_git(&["add", "base.txt"]);
    run_git(&["commit", "--no-gpg-sign", "-m", "base"]);
    let merge_base = run_git(&["rev-parse", "HEAD"]);

    run_git(&["switch", "-c", "pull-request"]);
    fs::write(repo.join("first.txt"), "first\n").expect("write first");
    run_git(&["add", "first.txt"]);
    run_git(&["commit", "--no-gpg-sign", "-m", "first PR commit"]);
    let first_pr_commit = run_git(&["rev-parse", "HEAD"]);
    fs::write(repo.join("second.txt"), "second\n").expect("write second");
    run_git(&["add", "second.txt"]);
    run_git(&["commit", "--no-gpg-sign", "-m", "second PR commit"]);

    run_git(&["switch", "main"]);
    fs::write(repo.join("base-branch-only.txt"), "base branch\n").expect("write base-branch-only");
    run_git(&["add", "base-branch-only.txt"]);
    run_git(&["commit", "--no-gpg-sign", "-m", "advance base branch"]);
    let pr_base_tip = run_git(&["rev-parse", "HEAD"]);
    run_git(&["switch", "pull-request"]);

    let upstream = tmp.path().join("upstream.git");
    let upstream_init = StdCommand::new("git")
        .current_dir(tmp.path())
        .args(["init", "--bare", upstream.to_str().expect("utf8")])
        .output()
        .expect("create bare upstream");
    assert!(
        upstream_init.status.success(),
        "create bare upstream failed"
    );
    run_git(&["push", upstream.to_str().expect("utf8"), "main:main"]);

    let worktree = tmp.path().join("pr-worktree");
    let clone = StdCommand::new("git")
        .current_dir(tmp.path())
        .args([
            "clone",
            "--no-local",
            "--single-branch",
            "--branch",
            "pull-request",
            repo.to_str().expect("utf8"),
            worktree.to_str().expect("utf8"),
        ])
        .output()
        .expect("clone PR worktree");
    assert!(clone.status.success(), "clone PR worktree failed");
    let url_rewrite = format!("url.{}.insteadOf", upstream.display());
    let config = StdCommand::new("git")
        .current_dir(&worktree)
        .args([
            "config",
            "--add",
            &url_rewrite,
            "https://github.com/bitcoindevkit/bdk_wallet.git",
        ])
        .output()
        .expect("configure local upstream URL rewrite");
    assert!(config.status.success(), "configure local upstream failed");
    assert!(
        StdCommand::new("git")
            .current_dir(&worktree)
            .args([
                "rev-parse",
                "--verify",
                &format!("{pr_base_tip}^{{commit}}")
            ])
            .output()
            .expect("check absent base commit")
            .status
            .code()
            .is_some_and(|code| code != 0),
        "the worktree should not have the reported base commit before fetch"
    );

    let gh = fake_bin.join("gh");
    fs::write(
        &gh,
        format!(
            "#!/bin/sh\ncase \"$*\" in\n  *baseRefName*) printf '%s\\n' '{{\"baseRefName\":\"main\",\"baseRefOid\":\"{pr_base_tip}\"}}' ;;\n  *'issue list'*) printf '%s\\n' '[]' ;;\n  *) printf '%s\\n' '{{\"body\":null,\"reviews\":[],\"comments\":[]}}' ;;\nesac\n"
        ),
    )
    .expect("write fake gh");
    let mut permissions = fs::metadata(&gh).expect("metadata").permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&gh, permissions).expect("chmod gh");
    let path = std::env::var_os("PATH").expect("PATH");
    let mut path_parts = vec![fake_bin];
    path_parts.extend(std::env::split_paths(&path));
    let path = std::env::join_paths(path_parts).expect("join PATH");

    let review_output = bdk_test_cmd()
        .env("PATH", &path)
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "review",
            "bdk_wallet",
            "611",
            "--provider",
            "mock",
            "--worktree",
            worktree.to_str().expect("utf8"),
            "--format",
            "json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let review = parse_json_stdout(&review_output);
    assert_eq!(review["base_sha"], merge_base);

    let recon: Value = serde_json::from_slice(
        &fs::read(repro_dir.join(".bdk-test/pipeline/recon.json")).expect("read recon"),
    )
    .expect("parse recon");
    assert_eq!(
        recon["changed_files"],
        serde_json::json!(["first.txt", "second.txt"])
    );

    let resumed_output = bdk_test_cmd()
        .env("PATH", &path)
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "review",
            "bdk_wallet",
            "611",
            "--provider",
            "mock",
            "--offline",
            "--worktree",
            worktree.to_str().expect("utf8"),
            "--base-sha",
            &first_pr_commit,
            "--resume",
            "--format",
            "json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let resumed = parse_json_stdout(&resumed_output);
    assert_eq!(
        resumed["stages_executed"],
        serde_json::json!(["recon", "hunt", "validate", "draft"])
    );
    assert_eq!(resumed["stages_resumed"], serde_json::json!([]));
}

#[test]
fn review_grok_preset_passes_readonly_flags_and_per_role_models() {
    let tmp = TempDir::new().expect("tempdir");
    let worktree = tmp.path().join("wt-bdk-tx");
    let repro_dir = tmp.path().join("repro-pr47");
    let fake_bin = tmp.path().join("bin");
    fs::create_dir_all(worktree.join("src")).expect("mkdir src");
    fs::create_dir_all(&repro_dir).expect("mkdir repro");
    fs::create_dir_all(&fake_bin).expect("mkdir bin");

    let run_git = |args: &[&str]| {
        let output = StdCommand::new("git")
            .current_dir(&worktree)
            .args(args)
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    };
    run_git(&["init"]);
    run_git(&["config", "user.email", "test@example.com"]);
    run_git(&["config", "user.name", "Test User"]);
    fs::write(worktree.join("src/lib.rs"), "pub fn add() {}\n").expect("write src");
    run_git(&["add", "src/lib.rs"]);
    run_git(&["commit", "--no-gpg-sign", "-m", "add test source"]);
    let base_sha = run_git(&["rev-parse", "HEAD"]);

    let argv_log = tmp.path().join("grok-argv.log");
    let grok = fake_bin.join("grok");
    fs::write(
        &grok,
        format!(
            r#"#!/usr/bin/env bash
set -euo pipefail
{{
  printf 'BEGIN\n'
  printf '%s\n' "$@"
  printf 'END\n'
}} >> "{log}"
prompt=""
prev=""
for arg in "$@"; do
  if [[ "$prev" == "-p" ]]; then
    prompt="$arg"
  fi
  prev="$arg"
done
if [[ "$prompt" == *"Stage: validate"* ]]; then
  cat <<'EOF'
```json
{{
  "validated": [
    {{
      "finding_id": "G1",
      "verdict": "needs_review",
      "reason": "Recorded for the grok preset test."
    }}
  ]
}}
```
EOF
  exit 0
fi
if [[ "$prompt" == *"Hunt Angle: repro"* ]]; then
  cat <<'EOF'
```json
{{
  "findings": [
    {{
      "id": "G1",
      "title": "Sample finding",
      "angle": "repro",
      "severity": "informative",
      "location": {{ "file": "src/lib.rs", "start_line": 1, "end_line": 1 }},
      "summary": "Used to exercise validate.",
      "evidence": "src/lib.rs:1",
      "introduced_by_pr": true,
      "suggestion": null
    }}
  ]
}}
```
EOF
  exit 0
fi
cat <<'EOF'
```json
{{"findings":[]}}
```
EOF
"#,
            log = argv_log.display()
        ),
    )
    .expect("write fake grok");
    let mut perms = fs::metadata(&grok).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&grok, perms).expect("chmod grok");

    let provider_toml = tmp.path().join("providers.toml");
    fs::write(
        &provider_toml,
        r#"
[providers.grok]
command = "grok"
args = [
  "--no-auto-update",
  "--output-format", "plain",
  "--permission-mode", "dontAsk",
  "--allow", "Read",
  "--allow", "Grep",
  "--sandbox", "read-only",
  "-p", "{prompt}",
]
model = "grok-default"

[providers.grok.models]
hunt_repro = "grok-repro"
hunt_static_idioms = "grok-static"
hunt_test_gaps = "grok-tests"
validate = "grok-validate"
"#,
    )
    .expect("write providers.toml");

    let path = std::env::var_os("PATH").expect("PATH");
    let mut path_parts = vec![fake_bin];
    path_parts.extend(std::env::split_paths(&path));
    let path = std::env::join_paths(path_parts).expect("join PATH");

    bdk_test_cmd()
        .env("PATH", &path)
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "review",
            "bdk-tx",
            "47",
            "--provider",
            "grok",
            "--provider-config",
            provider_toml.to_str().expect("utf8"),
            "--worktree",
            worktree.to_str().expect("utf8"),
            "--offline",
            "--base-sha",
            &base_sha,
            "--format",
            "json",
        ])
        .assert()
        .success();

    let log = fs::read_to_string(&argv_log).expect("argv log");
    let invocations: Vec<Vec<&str>> = log
        .split("BEGIN\n")
        .filter(|chunk| !chunk.trim().is_empty())
        .map(|chunk| {
            chunk
                .split("END\n")
                .next()
                .unwrap_or("")
                .lines()
                .filter(|line| !line.is_empty())
                .collect()
        })
        .collect();
    assert!(
        invocations.len() >= 3,
        "expected hunt calls through fake grok, got {}",
        invocations.len()
    );

    for args in &invocations {
        assert!(args.contains(&"--permission-mode"), "{args:?}");
        assert!(args.contains(&"dontAsk"), "{args:?}");
        assert!(args.contains(&"--sandbox"), "{args:?}");
        assert!(args.contains(&"read-only"), "{args:?}");
        assert!(args.contains(&"-p"), "{args:?}");
        assert!(!args.contains(&"--always-approve"), "{args:?}");
    }

    let models: Vec<&str> = invocations
        .iter()
        .filter_map(|args| {
            args.windows(2)
                .find(|pair| pair[0] == "--model")
                .map(|pair| pair[1])
        })
        .collect();
    assert!(models.contains(&"grok-repro"), "{models:?}");
    assert!(models.contains(&"grok-static"), "{models:?}");
    assert!(models.contains(&"grok-tests"), "{models:?}");
    assert!(models.contains(&"grok-validate"), "{models:?}");
}

#[test]
fn offline_review_requires_an_explicit_base_commit() {
    let tmp = TempDir::new().expect("tempdir");
    let repro_dir = tmp.path().join("repro");
    fs::create_dir_all(&repro_dir).expect("mkdir repro");

    bdk_test_cmd()
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "review",
            "bdk_wallet",
            "611",
            "--provider",
            "mock",
            "--offline",
            "--format",
            "json",
        ])
        .assert()
        .failure()
        .stdout(predicates::str::contains(
            "offline review requires --base-sha",
        ));
}
