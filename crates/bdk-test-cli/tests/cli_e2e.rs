use assert_cmd::Command;
use predicates::prelude::*;
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command as StdCommand;
use tempfile::TempDir;

fn bdk_test_cmd() -> Command {
    Command::cargo_bin("bdk-test").expect("bdk-test binary should build")
}

fn parse_json_stdout(bytes: &[u8]) -> Value {
    let text = String::from_utf8(bytes.to_vec()).expect("stdout should be valid UTF-8");
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("invalid JSON stdout: {e}\n{text}"))
}

fn workspace_head() -> (std::path::PathBuf, String) {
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
fn doctor_format_json_reports_tools_and_paths() {
    let tmp = TempDir::new().expect("tempdir");
    let fake_wallet_repo = tmp.path().join("bdk_wallet");
    fs::create_dir_all(&fake_wallet_repo).expect("create fake repo dir");

    let output = bdk_test_cmd()
        .env("BDK_WALLET_REPO", &fake_wallet_repo)
        .args(["doctor", "--format", "json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let json = parse_json_stdout(&output);
    assert_eq!(json["ready"], Value::Bool(true));
    assert_eq!(json["tools"]["git"]["found"], Value::Bool(true));
    assert_eq!(json["tools"]["cargo"]["found"], Value::Bool(true));
    assert_eq!(
        json["paths"]["BDK_WALLET_REPO"]["configured"],
        Value::Bool(true)
    );
    assert_eq!(
        json["paths"]["BDK_WALLET_REPO"]["exists"],
        Value::Bool(true)
    );
}

#[test]
fn new_run_and_verify_happy_path() {
    let tmp = TempDir::new().expect("tempdir");
    let repro_dir = tmp.path().join("reviews").join("bdk_wallet-pr611");

    // 1. Scaffold new repro
    let new_out = bdk_test_cmd()
        .current_dir(tmp.path())
        .args(["new", "bdk_wallet", "611", "--format", "json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let new_json = parse_json_stdout(&new_out);
    assert_eq!(new_json["status"], "created");
    assert_eq!(new_json["repo"], "bdk_wallet");
    assert_eq!(new_json["pr_number"], 611);
    assert!(repro_dir.join("rust-repro/Cargo.toml").is_file());
    assert!(repro_dir.join("notes/pr-611-review.md").is_file());
    assert!(repro_dir.join("notes/pr-611-comments.md").is_file());
    assert_eq!(
        fs::read_to_string(repro_dir.join(".gitignore")).expect("read repro gitignore"),
        ".bdk-test/\n.worktrees/\nrust-repro/target/\n"
    );
    let main_rs = repro_dir.join("rust-repro/src/main.rs");
    let scaffold_source = fs::read_to_string(&main_rs).expect("read Rust scaffold");
    assert!(scaffold_source.contains("TODO: replace this with a regression test"));
    fs::write(
        main_rs,
        "#[test]\nfn tests_a_specific_regression() { assert_eq!(2 + 2, 4); }\n",
    )
    .expect("replace scaffold with test body");

    // 2. Run Rust repro and write run.json relative to caller CWD
    let rel_report = Path::new("reviews/bdk_wallet-pr611/.bdk-test/run.json");
    bdk_test_cmd()
        .current_dir(tmp.path())
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "run",
            "--report",
            rel_report.to_str().expect("utf8"),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("bdk-test run: passed"));

    let report_path = tmp.path().join(rel_report);
    assert!(
        report_path.is_file(),
        "run.json should be written relative to CWD"
    );
    let report_raw = fs::read_to_string(&report_path).expect("read run.json");
    let report_json: Value = serde_json::from_str(&report_raw).expect("parse run.json");
    assert_eq!(report_json["schema_version"], 2);
    assert_eq!(report_json["status"], "passed");
    assert_eq!(report_json["exit_code"], 0);
    assert_eq!(report_json["backend_strategy"], "rust-repro");

    // 3. Verify with --require-run-report --format json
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
    assert_eq!(verify_json["schema_version"], 1);
    assert_eq!(verify_json["command"], "verify");
    assert_eq!(verify_json["status"], "passed");
    assert_eq!(verify_json["exit_code"], 0);
    assert_eq!(verify_json["ai_slop"], "low");
    assert_eq!(
        verify_json["errors"]
            .as_array()
            .expect("errors array")
            .len(),
        0
    );
}

#[test]
fn verify_fails_when_required_run_report_is_missing() {
    let tmp = TempDir::new().expect("tempdir");
    let repro_dir = tmp.path().join("custom-repro");

    bdk_test_cmd()
        .current_dir(tmp.path())
        .args([
            "new",
            "bdk",
            "101",
            "--dir",
            repro_dir.to_str().expect("utf8"),
        ])
        .assert()
        .success();

    let out = bdk_test_cmd()
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "verify",
            "--require-run-report",
            "--format",
            "json",
        ])
        .assert()
        .failure()
        .code(1)
        .get_output()
        .stdout
        .clone();

    let json = parse_json_stdout(&out);
    assert_eq!(json["status"], "failed");
    assert_eq!(json["exit_code"], 1);
    let errors = json["errors"].as_array().expect("errors array");
    assert!(
        errors
            .iter()
            .any(|e| e.as_str().unwrap_or("").contains("run.json")),
        "expected missing run.json error, got {errors:?}"
    );
}

#[test]
fn verify_fails_on_stray_root_notes_and_mismatched_ai_slop() {
    let tmp = TempDir::new().expect("tempdir");
    let repro_dir = tmp.path().join("repro");

    bdk_test_cmd()
        .current_dir(tmp.path())
        .args([
            "new",
            "bdk_wallet",
            "77",
            "--dir",
            repro_dir.to_str().expect("utf8"),
        ])
        .assert()
        .success();

    // Introduce stray root file
    fs::write(repro_dir.join("notes.md"), "stray notes").expect("write stray notes.md");
    fs::write(repro_dir.join("draft-comment.md"), "stray draft").expect("write stray draft");

    // Introduce ai_slop mismatch (manifest has "low", notes set to "high") and remove Code & style
    fs::write(
        repro_dir.join("notes/pr-77-review.md"),
        "# Review\n\n- AI slop: high\n",
    )
    .expect("overwrite review notes");

    let out = bdk_test_cmd()
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "verify",
            "--format",
            "json",
        ])
        .assert()
        .failure()
        .code(1)
        .get_output()
        .stdout
        .clone();

    let json = parse_json_stdout(&out);
    assert_eq!(json["status"], "failed");
    let errors: Vec<&str> = json["errors"]
        .as_array()
        .expect("errors")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        errors.iter().any(|e| e.contains("notes.md")),
        "expected stray notes.md error, got {errors:?}"
    );
    assert!(
        errors.iter().any(|e| e.contains("draft-comment.md")),
        "expected stray draft-comment.md error, got {errors:?}"
    );
    assert!(
        errors.iter().any(|e| e.contains("ai_slop mismatch")),
        "expected ai_slop mismatch error, got {errors:?}"
    );
    assert!(
        errors.iter().any(|e| e.contains("Code & style")),
        "expected missing Code & style heading error, got {errors:?}"
    );
}

#[test]
fn run_executes_legacy_repro_sh_and_records_pass_and_fail() {
    let tmp = TempDir::new().expect("tempdir");
    let repro_dir = tmp.path().join("legacy-repro");
    fs::create_dir_all(&repro_dir).expect("mkdir");

    // Passing legacy repro.sh
    let script_path = repro_dir.join("repro.sh");
    fs::write(
        &script_path,
        "#!/usr/bin/env bash\nset -euo pipefail\necho legacy-ok\n",
    )
    .expect("write passing repro.sh");

    let report_rel = Path::new("reports/legacy-pass.json");
    bdk_test_cmd()
        .current_dir(tmp.path())
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "run",
            "--report",
            report_rel.to_str().expect("utf8"),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("legacy-ok"));

    let pass_report: Value =
        serde_json::from_str(&fs::read_to_string(tmp.path().join(report_rel)).expect("read"))
            .expect("parse");
    assert_eq!(pass_report["schema_version"], 2);
    assert_eq!(pass_report["backend_strategy"], "legacy-script");
    assert_eq!(pass_report["status"], "passed");
    assert_eq!(pass_report["exit_code"], 0);

    // Failing legacy repro.sh
    fs::write(
        &script_path,
        "#!/usr/bin/env bash\necho boom >&2\nexit 42\n",
    )
    .expect("write failing repro.sh");

    let fail_report_rel = Path::new("reports/legacy-fail.json");
    bdk_test_cmd()
        .current_dir(tmp.path())
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "run",
            "--report",
            fail_report_rel.to_str().expect("utf8"),
        ])
        .assert()
        .failure()
        .code(42);

    let fail_report: Value =
        serde_json::from_str(&fs::read_to_string(tmp.path().join(fail_report_rel)).expect("read"))
            .expect("parse");
    assert_eq!(fail_report["status"], "failed");
    assert_eq!(fail_report["exit_code"], 42);
}

#[test]
fn review_mock_provider_runs_full_pipeline_and_returns_structured_json() {
    let tmp = TempDir::new().expect("tempdir");
    let repro_dir = tmp.path().join("bdk-tx-pr55");
    fs::create_dir_all(&repro_dir).expect("mkdir");
    let (worktree, base_sha) = workspace_head();

    let out = bdk_test_cmd()
        .args([
            "--repro-dir",
            repro_dir.to_str().expect("utf8"),
            "review",
            "bdk-tx",
            "55",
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

    let json = parse_json_stdout(&out);
    assert_eq!(json["status"], "completed");
    assert_eq!(json["repo"], "bdk-tx");
    assert_eq!(json["pr_number"], 55);
    assert_eq!(json["provider"], "mock");
    assert_eq!(json["action"], "tack");
    assert!(repro_dir.join("notes/pr-55-review.md").is_file());
    assert!(repro_dir.join("notes/pr-55-comments.md").is_file());
}

#[test]
fn checkout_fetches_pr_head_into_detached_worktree() {
    let tmp = TempDir::new().expect("tempdir");
    let origin_dir = tmp.path().join("origin.git");
    let local_repo = tmp.path().join("local-repo");
    let worktree_dir = tmp.path().join("wt-pr42");

    // Set up a bare origin repository with a commit and a refs/pull/42/head ref.
    let run_git = |cwd: &Path, args: &[&str]| {
        let status = StdCommand::new("git")
            .current_dir(cwd)
            .args(args)
            .status()
            .expect("run git");
        assert!(status.success(), "git {args:?} failed in {}", cwd.display());
    };

    fs::create_dir_all(&origin_dir).expect("mkdir origin");
    run_git(&origin_dir, &["init", "--bare"]);

    fs::create_dir_all(&local_repo).expect("mkdir local");
    run_git(&local_repo, &["init"]);
    run_git(&local_repo, &["config", "user.email", "test@example.com"]);
    run_git(&local_repo, &["config", "user.name", "Test User"]);
    fs::write(local_repo.join("README.md"), "hello\n").expect("write readme");
    run_git(&local_repo, &["add", "README.md"]);
    run_git(&local_repo, &["commit", "--no-gpg-sign", "-m", "initial"]);
    run_git(
        &local_repo,
        &[
            "remote",
            "add",
            "origin",
            origin_dir.to_str().expect("utf8"),
        ],
    );
    run_git(&local_repo, &["push", "origin", "HEAD:refs/pull/42/head"]);

    let out = bdk_test_cmd()
        .env("BDK_REPO", &local_repo)
        .args([
            "checkout",
            "bdk",
            "42",
            "--worktree",
            worktree_dir.to_str().expect("utf8"),
            "--format",
            "json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let json = parse_json_stdout(&out);
    assert_eq!(json["status"], "ok");
    assert_eq!(json["repo"], "bdk");
    assert_eq!(json["pr_number"], 42);
    assert!(worktree_dir.join("README.md").is_file());
    assert!(!json["head_sha"].as_str().unwrap_or("").is_empty());
}
