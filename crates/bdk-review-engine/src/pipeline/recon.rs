use crate::domain::{ExistingComment, OpenIssue, PrTarget, ReconOutput};
use crate::error::Result;
use crate::feedback;
use serde::Deserialize;
use std::path::Path;
use tokio::process::Command;

/// Stage 1 (`recon`): gather git diff metadata, optional GitHub PR comments/open issues,
/// and prior cross-run feedback memory.
pub async fn run_recon(
    target: &PrTarget,
    feedback_path: &Path,
    offline: bool,
) -> Result<ReconOutput> {
    let (changed_files, diff_summary) = collect_git_diff(target).await;

    let (pr_body, existing_comments, open_issues) = if offline {
        (None, Vec::new(), Vec::new())
    } else {
        let slug = target.repo.github_slug();
        let (body, comments) = collect_gh_pr_details(&slug, target.pr_number).await;
        let issues = collect_gh_open_issues(&slug).await;
        (body, comments, issues)
    };

    let memory = feedback::load_feedback(feedback_path, target.repo.as_str())?;
    let previous_audited_sha = memory.last_audited_commits.get(&target.pr_number).cloned();

    Ok(ReconOutput {
        target: target.clone(),
        pr_body,
        changed_files,
        diff_summary,
        existing_comments,
        open_issues,
        settled_claims: memory.settled_claims,
        previous_audited_sha,
    })
}

async fn collect_git_diff(target: &PrTarget) -> (Vec<String>, String) {
    if target.base_sha.trim().is_empty() || target.head_sha.trim().is_empty() {
        return (Vec::new(), String::new());
    }

    let range = format!("{}..{}", target.base_sha, target.head_sha);

    let changed_files = match run_command_stdout(
        "git",
        &[
            "-C",
            &target.worktree_path.to_string_lossy(),
            "diff",
            "--name-only",
            &range,
        ],
    )
    .await
    {
        Some(out) => out
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(ToOwned::to_owned)
            .collect(),
        None => Vec::new(),
    };

    let diff_summary = run_command_stdout(
        "git",
        &[
            "-C",
            &target.worktree_path.to_string_lossy(),
            "diff",
            "--stat",
            &range,
        ],
    )
    .await
    .map(|s| s.trim().to_string())
    .unwrap_or_default();

    (changed_files, diff_summary)
}

async fn collect_gh_pr_details(
    slug: &str,
    pr_number: u64,
) -> (Option<String>, Vec<ExistingComment>) {
    let pr_str = pr_number.to_string();
    let Some(stdout) = run_command_stdout(
        "gh",
        &[
            "pr",
            "view",
            &pr_str,
            "--repo",
            slug,
            "--json",
            "body,reviews,comments",
        ],
    )
    .await
    else {
        return (None, Vec::new());
    };

    parse_gh_pr_details(&stdout)
}

async fn collect_gh_open_issues(slug: &str) -> Vec<OpenIssue> {
    let Some(stdout) = run_command_stdout(
        "gh",
        &[
            "issue",
            "list",
            "--repo",
            slug,
            "--state",
            "open",
            "--limit",
            "50",
            "--json",
            "number,title,url",
        ],
    )
    .await
    else {
        return Vec::new();
    };

    parse_gh_open_issues(&stdout)
}

async fn run_command_stdout(program: &str, args: &[&str]) -> Option<String> {
    let output = match Command::new(program).args(args).output().await {
        Ok(out) => out,
        Err(err) => {
            tracing::debug!(%program, error = %err, "recon subprocess unavailable");
            return None;
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        tracing::debug!(
            %program,
            code = ?output.status.code(),
            stderr = %stderr.trim(),
            "recon subprocess returned non-zero status"
        );
        return None;
    }

    String::from_utf8(output.stdout).ok()
}

#[derive(Debug, Deserialize)]
struct GhAuthor {
    login: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhComment {
    author: Option<GhAuthor>,
    body: Option<String>,
    path: Option<String>,
    line: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct GhReview {
    author: Option<GhAuthor>,
    body: Option<String>,
    #[serde(default)]
    comments: Vec<GhComment>,
}

#[derive(Debug, Deserialize)]
struct GhPrView {
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    comments: Vec<GhComment>,
    #[serde(default)]
    reviews: Vec<GhReview>,
}

#[derive(Debug, Deserialize)]
struct GhIssue {
    number: u64,
    title: String,
    url: String,
}

fn parse_gh_pr_details(raw: &str) -> (Option<String>, Vec<ExistingComment>) {
    let Ok(view) = serde_json::from_str::<GhPrView>(raw) else {
        return (None, Vec::new());
    };

    let pr_body = view
        .body
        .map(|b| b.trim().to_string())
        .filter(|b| !b.is_empty());

    let mut out = Vec::new();

    for comment in view.comments {
        if let Some(parsed) = convert_gh_comment(comment) {
            out.push(parsed);
        }
    }

    for review in view.reviews {
        let author = review
            .author
            .and_then(|a| a.login)
            .unwrap_or_else(|| "unknown".to_string());
        if let Some(body) = review.body.map(|b| b.trim().to_string()) {
            if !body.is_empty() {
                out.push(ExistingComment {
                    author,
                    body,
                    path: None,
                    line: None,
                });
            }
        }
        for comment in review.comments {
            if let Some(parsed) = convert_gh_comment(comment) {
                out.push(parsed);
            }
        }
    }

    (pr_body, out)
}

#[cfg(test)]
fn parse_gh_pr_comments(raw: &str) -> Vec<ExistingComment> {
    parse_gh_pr_details(raw).1
}

fn convert_gh_comment(comment: GhComment) -> Option<ExistingComment> {
    let body = comment.body?.trim().to_string();
    if body.is_empty() {
        return None;
    }
    let author = comment
        .author
        .and_then(|a| a.login)
        .unwrap_or_else(|| "unknown".to_string());
    Some(ExistingComment {
        author,
        body,
        path: comment.path,
        line: comment.line,
    })
}

fn parse_gh_open_issues(raw: &str) -> Vec<OpenIssue> {
    let Ok(issues) = serde_json::from_str::<Vec<GhIssue>>(raw) else {
        return Vec::new();
    };

    issues
        .into_iter()
        .map(|issue| OpenIssue {
            number: issue.number,
            title: issue.title,
            url: issue.url,
            keywords: Vec::new(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{BdkRepo, FeedbackMemory, SettledClaim};
    use chrono::Utc;
    use std::process::Command as StdCommand;
    use tempfile::TempDir;

    fn run_git(dir: &Path, args: &[&str]) -> String {
        let out = StdCommand::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .expect("git should execute");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout)
            .expect("utf8 stdout")
            .trim()
            .to_string()
    }

    #[tokio::test]
    async fn recon_handles_non_git_dir_and_loads_feedback() {
        let dir = TempDir::new().expect("tempdir");
        let feedback_path = dir.path().join("feedback/bdk_wallet.json");

        let mut mem = FeedbackMemory {
            repo: "bdk_wallet".to_string(),
            ..Default::default()
        };
        feedback::record_audit(
            &mut mem,
            42,
            "deadbeef".to_string(),
            vec![SettledClaim {
                claim: "Intentional API change".to_string(),
                resolution: "Maintainer approved".to_string(),
                reference_url: Some("https://github.com/bitcoindevkit/bdk_wallet/pull/42".into()),
                recorded_at: Utc::now(),
            }],
        );
        feedback::save_feedback(&feedback_path, &mem).expect("save feedback");

        let target = PrTarget {
            repo: BdkRepo::BdkWallet,
            pr_number: 42,
            pr_url: "https://github.com/bitcoindevkit/bdk_wallet/pull/42".to_string(),
            head_sha: "abc123".to_string(),
            base_sha: "def456".to_string(),
            worktree_path: dir.path().to_path_buf(),
            repro_dir: dir.path().join("repro"),
        };

        let out = run_recon(&target, &feedback_path, true)
            .await
            .expect("recon should succeed gracefully");

        assert!(out.changed_files.is_empty());
        assert!(out.diff_summary.is_empty());
        assert!(out.existing_comments.is_empty());
        assert!(out.open_issues.is_empty());
        assert_eq!(out.previous_audited_sha.as_deref(), Some("deadbeef"));
        assert_eq!(out.settled_claims.len(), 1);
    }

    #[tokio::test]
    async fn recon_collects_git_diff_from_real_repo() {
        let dir = TempDir::new().expect("tempdir");
        let repo_dir = dir.path().join("repo");
        std::fs::create_dir_all(&repo_dir).expect("mkdir");

        run_git(&repo_dir, &["init"]);
        run_git(&repo_dir, &["config", "user.email", "test@example.com"]);
        run_git(&repo_dir, &["config", "user.name", "Test User"]);
        run_git(&repo_dir, &["config", "commit.gpgsign", "false"]);

        std::fs::write(repo_dir.join("lib.rs"), "pub fn a() {}\n").expect("write");
        run_git(&repo_dir, &["add", "."]);
        run_git(&repo_dir, &["commit", "-m", "initial"]);
        let base_sha = run_git(&repo_dir, &["rev-parse", "HEAD"]);

        std::fs::write(repo_dir.join("lib.rs"), "pub fn a() {}\npub fn b() {}\n").expect("write");
        run_git(&repo_dir, &["add", "."]);
        run_git(&repo_dir, &["commit", "-m", "add b"]);
        let head_sha = run_git(&repo_dir, &["rev-parse", "HEAD"]);

        let target = PrTarget {
            repo: BdkRepo::BdkWallet,
            pr_number: 7,
            pr_url: "https://github.com/bitcoindevkit/bdk_wallet/pull/7".to_string(),
            head_sha,
            base_sha,
            worktree_path: repo_dir,
            repro_dir: dir.path().join("repro"),
        };

        let out = run_recon(&target, &dir.path().join("missing-feedback.json"), true)
            .await
            .expect("recon should succeed");

        assert_eq!(out.changed_files, vec!["lib.rs"]);
        assert!(out.diff_summary.contains("lib.rs"));
        assert_eq!(out.previous_audited_sha, None);
    }

    #[test]
    fn parses_gh_pr_comments_and_open_issues() {
        let pr_json = r#"{
            "comments": [
                {"author": {"login": "alice"}, "body": "Looks good overall"},
                {"author": {"login": "bot"}, "body": "   "}
            ],
            "reviews": [
                {
                    "author": {"login": "bob"},
                    "body": "Please check overflow",
                    "comments": [
                        {"author": {"login": "bob"}, "body": "Use checked_add", "path": "src/lib.rs", "line": 12}
                    ]
                }
            ]
        }"#;
        let comments = parse_gh_pr_comments(pr_json);
        assert_eq!(comments.len(), 3);
        assert_eq!(comments[0].author, "alice");
        assert_eq!(comments[2].path.as_deref(), Some("src/lib.rs"));
        assert_eq!(comments[2].line, Some(12));

        let issues_json = r#"[
            {"number": 99, "title": "Fee overflow", "url": "https://github.com/bitcoindevkit/bdk_wallet/issues/99"}
        ]"#;
        let issues = parse_gh_open_issues(issues_json);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].number, 99);
        assert_eq!(issues[0].title, "Fee overflow");
    }
}
