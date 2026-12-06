use crate::domain::{FileLineRef, Finding, OpenIssue};
use crate::error::{EngineError, Result};
use std::collections::BTreeSet;
use std::path::{Component, Path};

const STOPWORDS: &[&str] = &[
    "about", "after", "again", "against", "also", "been", "before", "being", "between", "both",
    "could", "does", "doing", "down", "during", "each", "from", "further", "have", "having",
    "here", "into", "just", "made", "make", "more", "most", "only", "other", "over", "same",
    "should", "some", "such", "than", "that", "their", "them", "then", "there", "these", "they",
    "this", "those", "through", "under", "until", "used", "using", "very", "were", "what", "when",
    "where", "which", "while", "will", "with", "would",
];

/// Verify that a `FileLineRef` resolves safely inside `repo_root`, exists as a file,
/// and has valid 1-indexed inclusive line bounds within the file.
pub fn verify_file_line(repo_root: &Path, loc: &FileLineRef) -> Result<()> {
    if loc.file.trim().is_empty() {
        return Err(EngineError::InvalidFileLine("empty file path".to_string()));
    }

    if loc.start_line < 1 {
        return Err(EngineError::InvalidFileLine(format!(
            "{}: start_line must be >= 1, got {}",
            loc.file, loc.start_line
        )));
    }

    if loc.start_line > loc.end_line {
        return Err(EngineError::InvalidFileLine(format!(
            "{}: start_line ({}) > end_line ({})",
            loc.file, loc.start_line, loc.end_line
        )));
    }

    let rel_path = Path::new(&loc.file);
    if rel_path.is_absolute() {
        return Err(EngineError::InvalidFileLine(format!(
            "absolute path rejected: {}",
            loc.file
        )));
    }

    for component in rel_path.components() {
        match component {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(EngineError::InvalidFileLine(format!(
                    "path traversal rejected: {}",
                    loc.file
                )));
            }
            Component::CurDir | Component::Normal(_) => {}
        }
    }

    let canon_root = std::fs::canonicalize(repo_root).map_err(|e| {
        EngineError::InvalidFileLine(format!(
            "cannot canonicalize repo root {}: {e}",
            repo_root.display()
        ))
    })?;

    let candidate = repo_root.join(rel_path);
    if !candidate.exists() {
        return Err(EngineError::InvalidFileLine(format!(
            "file does not exist: {}",
            loc.file
        )));
    }

    let canon_file = std::fs::canonicalize(&candidate).map_err(|e| {
        EngineError::InvalidFileLine(format!("cannot canonicalize {}: {e}", loc.file))
    })?;

    if !canon_file.starts_with(&canon_root) {
        return Err(EngineError::InvalidFileLine(format!(
            "canonicalized path escapes repo root: {}",
            loc.file
        )));
    }

    if !canon_file.is_file() {
        return Err(EngineError::InvalidFileLine(format!(
            "path is not a regular file: {}",
            loc.file
        )));
    }

    let content = std::fs::read_to_string(&canon_file).map_err(|e| EngineError::Io {
        path: canon_file.clone(),
        source: e,
    })?;

    let total_lines = content.lines().count();
    if loc.end_line > total_lines {
        return Err(EngineError::InvalidFileLine(format!(
            "{}: end_line ({}) exceeds total lines ({})",
            loc.file, loc.end_line, total_lines
        )));
    }

    Ok(())
}

/// Deterministic token-overlap matcher between a finding and known open issues.
///
/// Extracts lowercased alphanumeric tokens of length >= 4 (ignoring common stopwords).
/// Returns the best matching issue when token overlap is >= 2 or >= 40% of the issue's
/// title tokens.
pub fn match_open_issue<'a>(
    finding: &Finding,
    open_issues: &'a [OpenIssue],
) -> Option<&'a OpenIssue> {
    let mut finding_tokens = tokenize(&finding.title);
    finding_tokens.extend(tokenize(&finding.summary));

    if finding_tokens.is_empty() {
        return None;
    }

    let mut best: Option<(&'a OpenIssue, usize, usize)> = None;

    for issue in open_issues {
        let title_tokens = tokenize(&issue.title);
        let mut issue_tokens = title_tokens.clone();
        for kw in &issue.keywords {
            issue_tokens.extend(tokenize(kw));
        }

        if issue_tokens.is_empty() {
            continue;
        }

        let overlap = finding_tokens.intersection(&issue_tokens).count();
        if overlap == 0 {
            continue;
        }

        let ratio_bps = if title_tokens.is_empty() {
            0
        } else {
            (overlap * 10_000) / title_tokens.len()
        };

        let meets_threshold = overlap >= 2 || (!title_tokens.is_empty() && ratio_bps >= 4_000);
        if !meets_threshold {
            continue;
        }

        let is_better = match best {
            None => true,
            Some((best_issue, best_overlap, best_ratio)) => {
                (overlap, ratio_bps, std::cmp::Reverse(issue.number))
                    > (
                        best_overlap,
                        best_ratio,
                        std::cmp::Reverse(best_issue.number),
                    )
            }
        };

        if is_better {
            best = Some((issue, overlap, ratio_bps));
        }
    }

    best.map(|(issue, _, _)| issue)
}

/// Deduplicate findings sharing the same `(file, start_line)` or same normalized title,
/// keeping the highest severity (`Blocking` < `NonBlocking` < `Informative` via `Ord`).
///
/// Returns `(deduped, dropped_count)`.
pub fn dedupe_findings(findings: Vec<Finding>) -> (Vec<Finding>, usize) {
    struct Group {
        winner: Finding,
        titles: BTreeSet<String>,
        locations: BTreeSet<(String, usize)>,
    }

    let original_len = findings.len();
    let mut groups: Vec<Group> = Vec::with_capacity(original_len);

    for candidate in findings {
        let cand_title = normalize_title(&candidate.title);
        let cand_loc = location_key(&candidate).map(|(f, l)| (f.to_string(), l));

        let matched_indices: Vec<usize> = groups
            .iter()
            .enumerate()
            .filter_map(|(idx, group)| {
                let same_title = group.titles.contains(&cand_title);
                let same_loc = cand_loc
                    .as_ref()
                    .is_some_and(|loc| group.locations.contains(loc));
                if same_title || same_loc {
                    Some(idx)
                } else {
                    None
                }
            })
            .collect();

        if matched_indices.is_empty() {
            let mut titles = BTreeSet::new();
            titles.insert(cand_title);
            let mut locations = BTreeSet::new();
            if let Some(loc) = cand_loc {
                locations.insert(loc);
            }
            groups.push(Group {
                winner: candidate,
                titles,
                locations,
            });
            continue;
        }

        // Merge all matched groups and the candidate into the first matched group.
        let first_idx = matched_indices[0];
        let mut merged_titles = BTreeSet::new();
        merged_titles.insert(cand_title);
        let mut merged_locations = BTreeSet::new();
        if let Some(loc) = cand_loc {
            merged_locations.insert(loc);
        }

        // Pick highest severity (lowest Ord); on tie, prefer earliest existing group winner.
        let mut winner = groups[first_idx].winner.clone();
        for &idx in &matched_indices {
            let g = &groups[idx];
            merged_titles.extend(g.titles.iter().cloned());
            merged_locations.extend(g.locations.iter().cloned());
            if g.winner.severity < winner.severity {
                winner = g.winner.clone();
            }
        }
        if candidate.severity < winner.severity {
            winner = candidate;
        }

        groups[first_idx] = Group {
            winner,
            titles: merged_titles,
            locations: merged_locations,
        };
        for &idx in matched_indices.iter().skip(1).rev() {
            groups.remove(idx);
        }
    }

    let kept: Vec<Finding> = groups.into_iter().map(|g| g.winner).collect();
    let dropped = original_len - kept.len();
    (kept, dropped)
}

fn location_key(finding: &Finding) -> Option<(&str, usize)> {
    finding
        .location
        .as_ref()
        .map(|loc| (loc.file.as_str(), loc.start_line))
}

fn normalize_title(title: &str) -> String {
    title
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn tokenize(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .map(|tok| tok.to_ascii_lowercase())
        .filter(|tok| tok.len() >= 4 && !STOPWORDS.contains(&tok.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{FindingSeverity, HuntAngle};
    use proptest::prelude::*;
    use std::fs;
    use tempfile::TempDir;

    fn sample_finding(
        id: &str,
        title: &str,
        severity: FindingSeverity,
        location: Option<FileLineRef>,
    ) -> Finding {
        Finding {
            id: id.to_string(),
            title: title.to_string(),
            angle: HuntAngle::StaticIdioms,
            severity,
            location,
            summary: "summary".to_string(),
            evidence: "evidence".to_string(),
            introduced_by_pr: true,
            suggestion: None,
        }
    }

    #[test]
    fn verify_file_line_accepts_valid_range() {
        let dir = TempDir::new().expect("tempdir");
        let file_path = dir.path().join("src/lib.rs");
        fs::create_dir_all(file_path.parent().expect("parent")).expect("mkdir");
        fs::write(&file_path, "line1\nline2\nline3\n").expect("write");

        let loc = FileLineRef {
            file: "src/lib.rs".to_string(),
            start_line: 1,
            end_line: 3,
        };
        verify_file_line(dir.path(), &loc).expect("valid line range should pass");
    }

    #[test]
    fn verify_file_line_rejects_traversal_and_bounds() {
        let dir = TempDir::new().expect("tempdir");
        let file_path = dir.path().join("lib.rs");
        fs::write(&file_path, "a\nb\n").expect("write");

        let traversal = FileLineRef {
            file: "../etc/passwd".to_string(),
            start_line: 1,
            end_line: 1,
        };
        assert!(matches!(
            verify_file_line(dir.path(), &traversal),
            Err(EngineError::InvalidFileLine(_))
        ));

        let abs = FileLineRef {
            file: file_path.to_string_lossy().to_string(),
            start_line: 1,
            end_line: 1,
        };
        assert!(matches!(
            verify_file_line(dir.path(), &abs),
            Err(EngineError::InvalidFileLine(_))
        ));

        let zero_start = FileLineRef {
            file: "lib.rs".to_string(),
            start_line: 0,
            end_line: 1,
        };
        assert!(matches!(
            verify_file_line(dir.path(), &zero_start),
            Err(EngineError::InvalidFileLine(_))
        ));

        let inverted = FileLineRef {
            file: "lib.rs".to_string(),
            start_line: 2,
            end_line: 1,
        };
        assert!(matches!(
            verify_file_line(dir.path(), &inverted),
            Err(EngineError::InvalidFileLine(_))
        ));

        let oob = FileLineRef {
            file: "lib.rs".to_string(),
            start_line: 1,
            end_line: 3,
        };
        assert!(matches!(
            verify_file_line(dir.path(), &oob),
            Err(EngineError::InvalidFileLine(_))
        ));
    }

    #[test]
    fn match_open_issue_finds_best_overlap() {
        let finding = Finding {
            id: "F1".to_string(),
            title: "Wallet balance calculation overflows with unconfirmed coinbase".to_string(),
            angle: HuntAngle::Repro,
            severity: FindingSeverity::Blocking,
            location: None,
            summary: "Unconfirmed coinbase outputs break balance aggregation".to_string(),
            evidence: "test".to_string(),
            introduced_by_pr: true,
            suggestion: None,
        };

        let issues = vec![
            OpenIssue {
                number: 10,
                title: "Electrum timeout retry backoff".to_string(),
                url: "https://github.com/bitcoindevkit/bdk_wallet/issues/10".to_string(),
                keywords: vec![],
            },
            OpenIssue {
                number: 42,
                title: "Balance calculation fails on coinbase outputs".to_string(),
                url: "https://github.com/bitcoindevkit/bdk_wallet/issues/42".to_string(),
                keywords: vec!["unconfirmed".to_string()],
            },
        ];

        let matched = match_open_issue(&finding, &issues).expect("should match issue 42");
        assert_eq!(matched.number, 42);
    }

    #[test]
    fn match_open_issue_returns_none_below_threshold() {
        let finding = sample_finding(
            "F1",
            "Minor formatting nit in descriptor parser",
            FindingSeverity::Informative,
            None,
        );
        let issues = vec![OpenIssue {
            number: 99,
            title: "Sync engine persistence crash during reorg recovery".to_string(),
            url: "https://github.com/bitcoindevkit/bdk_wallet/issues/99".to_string(),
            keywords: vec![],
        }];

        assert!(match_open_issue(&finding, &issues).is_none());
    }

    #[test]
    fn dedupe_keeps_highest_severity() {
        let loc = FileLineRef {
            file: "src/wallet.rs".to_string(),
            start_line: 42,
            end_line: 45,
        };
        let f1 = sample_finding(
            "F1",
            "Missing bounds check",
            FindingSeverity::Informative,
            Some(loc.clone()),
        );
        let f2 = sample_finding(
            "F2",
            "Different title same line",
            FindingSeverity::Blocking,
            Some(loc),
        );
        let f3 = sample_finding(
            "F3",
            "  missing   bounds CHECK ",
            FindingSeverity::NonBlocking,
            None,
        );

        let (deduped, dropped) = dedupe_findings(vec![f1, f2, f3]);
        assert_eq!(deduped.len(), 1);
        assert_eq!(dropped, 2);
        assert_eq!(deduped[0].severity, FindingSeverity::Blocking);
    }

    fn arb_severity() -> impl Strategy<Value = FindingSeverity> {
        prop_oneof![
            Just(FindingSeverity::Blocking),
            Just(FindingSeverity::NonBlocking),
            Just(FindingSeverity::Informative),
        ]
    }

    fn arb_finding() -> impl Strategy<Value = Finding> {
        (
            "[A-Z][0-9]{1,3}",
            prop_oneof![
                Just("Null check missing".to_string()),
                Just("  null  check MISSING ".to_string()),
                Just("Overflow in fee rate".to_string()),
                Just("Unused error branch".to_string()),
                "[a-z ]{4,20}",
            ],
            arb_severity(),
            prop::option::of((
                prop_oneof![
                    Just("src/a.rs".to_string()),
                    Just("src/b.rs".to_string()),
                    Just("src/c.rs".to_string()),
                ],
                1usize..5,
            )),
        )
            .prop_map(|(id, title, severity, loc)| Finding {
                id,
                title,
                angle: HuntAngle::StaticIdioms,
                severity,
                location: loc.map(|(file, start)| FileLineRef {
                    file,
                    start_line: start,
                    end_line: start + 1,
                }),
                summary: "s".to_string(),
                evidence: "e".to_string(),
                introduced_by_pr: true,
                suggestion: None,
            })
    }

    proptest! {
        #[test]
        fn path_traversal_always_rejected(
            prefix in prop_oneof![Just(".."), Just("../.."), Just("a/../../b"), Just("/etc")],
            tail in "[a-zA-Z0-9._-]{1,16}",
        ) {
            let dir = TempDir::new().expect("tempdir");
            let loc = FileLineRef {
                file: format!("{prefix}/{tail}"),
                start_line: 1,
                end_line: 1,
            };
            prop_assert!(matches!(
                verify_file_line(dir.path(), &loc),
                Err(EngineError::InvalidFileLine(_))
            ));
        }

        #[test]
        fn line_bounds_enforced(
            line_count in 1usize..30,
            start_line in 0usize..40,
            end_line in 0usize..40,
        ) {
            let dir = TempDir::new().expect("tempdir");
            let content = (0..line_count).map(|i| format!("line {i}\n")).collect::<String>();
            fs::write(dir.path().join("sample.rs"), content).expect("write");

            let loc = FileLineRef {
                file: "sample.rs".to_string(),
                start_line,
                end_line,
            };
            let res = verify_file_line(dir.path(), &loc);
            let should_succeed = start_line >= 1 && start_line <= end_line && end_line <= line_count;
            prop_assert_eq!(res.is_ok(), should_succeed);
        }

        #[test]
        fn dedupe_is_idempotent_and_never_grows(xs in prop::collection::vec(arb_finding(), 0..25)) {
            let orig_len = xs.len();
            let (once, dropped_once) = dedupe_findings(xs);
            prop_assert!(once.len() <= orig_len);
            prop_assert_eq!(once.len() + dropped_once, orig_len);

            let (twice, dropped_twice) = dedupe_findings(once.clone());
            prop_assert_eq!(twice, once);
            prop_assert_eq!(dropped_twice, 0);
        }
    }
}
