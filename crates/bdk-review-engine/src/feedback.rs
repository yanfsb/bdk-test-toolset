use crate::domain::{FeedbackMemory, SettledClaim};
use crate::error::{EngineError, Result};
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Load per-repo feedback memory from `path`.
///
/// Returns a default [`FeedbackMemory`] initialized with `repo` if the file does not exist.
pub fn load_feedback(path: &Path, repo: &str) -> Result<FeedbackMemory> {
    let raw = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return Ok(FeedbackMemory {
                repo: repo.to_string(),
                ..Default::default()
            });
        }
        Err(source) => {
            return Err(EngineError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    };

    let mut memory: FeedbackMemory = serde_json::from_str(&raw)?;
    if memory.repo.is_empty() {
        memory.repo = repo.to_string();
    }
    Ok(memory)
}

/// Atomically persist `memory` to `path`, creating parent directories if needed.
pub fn save_feedback(path: &Path, memory: &FeedbackMemory) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|source| EngineError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }

    let serialized = serde_json::to_string_pretty(memory)?;
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("feedback.json");
    let tmp_name = format!(".{file_name}.tmp.{pid}.{seq}");
    let tmp_path = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => Path::new(&tmp_name).to_path_buf(),
    };

    std::fs::write(&tmp_path, serialized).map_err(|source| EngineError::Io {
        path: tmp_path.clone(),
        source,
    })?;

    if let Err(source) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(EngineError::Io {
            path: path.to_path_buf(),
            source,
        });
    }

    Ok(())
}

/// Record a completed PR audit commit and append any new settled claims,
/// deduplicating by normalized claim text.
pub fn record_audit(
    memory: &mut FeedbackMemory,
    pr_number: u64,
    head_sha: String,
    new_claims: Vec<SettledClaim>,
) {
    memory.last_audited_commits.insert(pr_number, head_sha);

    let mut seen: HashSet<String> = memory
        .settled_claims
        .iter()
        .map(|c| normalize_claim(&c.claim))
        .collect();

    for claim in new_claims {
        let key = normalize_claim(&claim.claim);
        if seen.insert(key) {
            memory.settled_claims.push(claim);
        }
    }
}

fn normalize_claim(claim: &str) -> String {
    claim
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        BuildInfo, CheckoutStatus, FileLineRef, Finding, FindingSeverity, HuntAngle, RunReportV2,
    };
    use chrono::{TimeZone, Utc};
    use proptest::prelude::*;
    use std::collections::BTreeMap;
    use tempfile::TempDir;

    #[test]
    fn load_missing_returns_default_for_repo() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("feedback/bdk_wallet.json");
        let mem = load_feedback(&path, "bdk_wallet").expect("should return default");
        assert_eq!(mem.repo, "bdk_wallet");
        assert!(mem.last_audited_commits.is_empty());
        assert!(mem.settled_claims.is_empty());
    }

    #[test]
    fn save_creates_parents_and_loads_back() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("nested/dir/bdk.json");
        let mut mem = FeedbackMemory {
            repo: "bdk".to_string(),
            ..Default::default()
        };
        record_audit(
            &mut mem,
            123,
            "abc1234".to_string(),
            vec![SettledClaim {
                claim: "Intentional API change".to_string(),
                resolution: "Confirmed by maintainer".to_string(),
                reference_url: Some("https://github.com/bitcoindevkit/bdk/pull/123".to_string()),
                recorded_at: Utc.timestamp_opt(1_700_000_000, 0).single().expect("ts"),
            }],
        );

        save_feedback(&path, &mem).expect("save should succeed");
        let loaded = load_feedback(&path, "bdk").expect("load should succeed");
        assert_eq!(loaded, mem);
    }

    #[test]
    fn record_audit_deduplicates_normalized_claims() {
        let ts = Utc.timestamp_opt(1_700_000_000, 0).single().expect("ts");
        let mut mem = FeedbackMemory {
            repo: "bdk_wallet".to_string(),
            ..Default::default()
        };

        record_audit(
            &mut mem,
            10,
            "sha1".to_string(),
            vec![
                SettledClaim {
                    claim: "Descriptor   checksum is optional".to_string(),
                    resolution: "by design".to_string(),
                    reference_url: None,
                    recorded_at: ts,
                },
                SettledClaim {
                    claim: "descriptor checksum IS optional ".to_string(),
                    resolution: "duplicate".to_string(),
                    reference_url: None,
                    recorded_at: ts,
                },
            ],
        );

        record_audit(
            &mut mem,
            10,
            "sha2".to_string(),
            vec![SettledClaim {
                claim: "DESCRIPTOR CHECKSUM IS OPTIONAL".to_string(),
                resolution: "still duplicate".to_string(),
                reference_url: None,
                recorded_at: ts,
            }],
        );

        assert_eq!(mem.last_audited_commits.get(&10), Some(&"sha2".to_string()));
        assert_eq!(mem.settled_claims.len(), 1);
    }

    fn arb_timestamp() -> impl Strategy<Value = chrono::DateTime<Utc>> {
        (0i64..2_000_000_000i64).prop_map(|secs| Utc.timestamp_opt(secs, 0).single().expect("ts"))
    }

    fn arb_settled_claim() -> impl Strategy<Value = SettledClaim> {
        (
            "[a-zA-Z0-9 _.-]{1,40}",
            "[a-zA-Z0-9 _.-]{1,40}",
            prop::option::of("https://github\\.com/bitcoindevkit/[a-z_]{3,10}/issues/[0-9]{1,5}"),
            arb_timestamp(),
        )
            .prop_map(
                |(claim, resolution, reference_url, recorded_at)| SettledClaim {
                    claim,
                    resolution,
                    reference_url,
                    recorded_at,
                },
            )
    }

    fn arb_feedback_memory() -> impl Strategy<Value = FeedbackMemory> {
        (
            "[a-z_-]{3,16}",
            prop::collection::btree_map(1u64..10_000, "[0-9a-f]{7,40}", 0..5),
            prop::collection::vec(arb_settled_claim(), 0..5),
        )
            .prop_map(
                |(repo, last_audited_commits, settled_claims)| FeedbackMemory {
                    repo,
                    last_audited_commits,
                    settled_claims,
                },
            )
    }

    fn arb_finding() -> impl Strategy<Value = Finding> {
        (
            "[A-Z][0-9]{1,3}",
            "[a-zA-Z0-9 _-]{1,40}",
            prop_oneof![
                Just(HuntAngle::Repro),
                Just(HuntAngle::StaticIdioms),
                Just(HuntAngle::TestGaps),
            ],
            prop_oneof![
                Just(FindingSeverity::Blocking),
                Just(FindingSeverity::NonBlocking),
                Just(FindingSeverity::Informative),
            ],
            prop::option::of(("[a-z/._-]{3,24}", 1usize..500, 0usize..20)).prop_map(|opt| {
                opt.map(|(file, start, delta)| FileLineRef {
                    file,
                    start_line: start,
                    end_line: start + delta,
                })
            }),
            "[a-zA-Z0-9 .,-]{1,50}",
            "[a-zA-Z0-9 .,-]{1,50}",
            any::<bool>(),
            prop::option::of("[a-zA-Z0-9 .,-]{1,40}"),
        )
            .prop_map(
                |(
                    id,
                    title,
                    angle,
                    severity,
                    location,
                    summary,
                    evidence,
                    introduced_by_pr,
                    suggestion,
                )| {
                    Finding {
                        id,
                        title,
                        angle,
                        severity,
                        location,
                        summary,
                        evidence,
                        introduced_by_pr,
                        suggestion,
                    }
                },
            )
    }

    fn arb_run_report() -> impl Strategy<Value = RunReportV2> {
        let meta = (
            1u32..5,
            "[a-z-]{3,16}",
            "[a-z/_-]{3,24}",
            "[0-9.]{3,10}",
            "[a-z]{3,12}",
            "[a-z-]{3,12}",
            ("[0-9a-f]{7}", "[0-9a-f]{7}"),
        );
        let exec = (
            "[a-z./_-]{3,20}",
            prop::collection::vec("[a-z0-9_-]{1,12}", 0..4),
            prop::option::of("[a-z/._-]{3,24}"),
            prop_oneof![Just("pass".to_string()), Just("fail".to_string())],
            -1i32..2,
            arb_timestamp(),
            0u64..3600,
        );

        (meta, exec).prop_map(
            |(
                (
                    schema_version,
                    command,
                    repro_dir,
                    toolset_version,
                    backend,
                    backend_strategy,
                    (wallet_sha, cli_sha),
                ),
                (script, argv, log_path, status, exit_code, started_at, duration_seconds),
            )| {
                let finished_at = started_at + chrono::Duration::seconds(duration_seconds as i64);
                let mut checkouts = BTreeMap::new();
                checkouts.insert(
                    "bdk_wallet".to_string(),
                    CheckoutStatus {
                        path: "/tmp/bdk_wallet".to_string(),
                        present: true,
                        sha: Some(wallet_sha.clone()),
                        dirty: Some(false),
                    },
                );
                RunReportV2 {
                    schema_version,
                    command,
                    repro_dir,
                    toolset_version,
                    backend,
                    backend_strategy,
                    build: BuildInfo {
                        wallet_sha,
                        cli_sha,
                    },
                    script,
                    argv,
                    log_path,
                    status,
                    exit_code,
                    started_at,
                    finished_at,
                    duration_seconds,
                    checkouts,
                }
            },
        )
    }

    proptest! {
        #[test]
        fn feedback_memory_roundtrip(memory in arb_feedback_memory()) {
            let dir = TempDir::new().expect("tempdir");
            let path = dir.path().join("feedback.json");
            save_feedback(&path, &memory).expect("save");
            let loaded = load_feedback(&path, &memory.repo).expect("load");
            prop_assert_eq!(loaded, memory);
        }

        #[test]
        fn finding_json_roundtrip(finding in arb_finding()) {
            let json = serde_json::to_string(&finding).expect("serialize");
            let parsed: Finding = serde_json::from_str(&json).expect("deserialize");
            prop_assert_eq!(parsed, finding);
        }

        #[test]
        fn run_report_v2_json_roundtrip(report in arb_run_report()) {
            let json = serde_json::to_string(&report).expect("serialize");
            let parsed: RunReportV2 = serde_json::from_str(&json).expect("deserialize");
            prop_assert_eq!(parsed, report);
        }
    }
}
