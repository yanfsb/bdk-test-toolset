pub mod draft;
pub mod hunt;
pub mod recon;
pub mod validate;

use crate::domain::{
    AiSlop, DraftOutput, HuntOutput, PipelineStage, PrTarget, ReconOutput, ValidateOutput,
};
use crate::error::{EngineError, Result};
use crate::pipeline::hunt::HuntProviders;
use crate::provider::AgentProvider;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

static STAGE_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Configuration for executing the 4-stage review pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineConfig {
    pub resume: bool,
    pub offline: bool,
    pub max_repair_turns: usize,
    pub feedback_dir: PathBuf,
    pub ai_slop: AiSlop,
}

/// Providers for stages that invoke an agent. Recon and draft stay engine-owned.
#[derive(Clone)]
pub struct StageProviders {
    pub hunt: HuntProviders,
    pub validate: Arc<dyn AgentProvider>,
}

impl StageProviders {
    pub fn uniform(provider: Arc<dyn AgentProvider>) -> Self {
        Self {
            hunt: HuntProviders::uniform(Arc::clone(&provider)),
            validate: provider,
        }
    }
}

/// Complete outputs and execution metadata from a pipeline run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineRunResult {
    pub recon: ReconOutput,
    pub hunt: HuntOutput,
    pub validate: ValidateOutput,
    pub draft: DraftOutput,
    pub stages_executed: Vec<PipelineStage>,
    pub stages_resumed: Vec<PipelineStage>,
}

/// Execute the staged review pipeline (`recon` -> `hunt` -> `validate` -> `draft`),
/// persisting each stage's JSON output under `<repro_dir>/.bdk-test/pipeline/`.
pub async fn run_pipeline(
    target: &PrTarget,
    provider: Arc<dyn AgentProvider>,
    config: &PipelineConfig,
) -> Result<PipelineRunResult> {
    run_pipeline_with_providers(target, StageProviders::uniform(provider), config).await
}

/// Execute the staged review pipeline with per-role agent providers.
pub async fn run_pipeline_with_providers(
    target: &PrTarget,
    providers: StageProviders,
    config: &PipelineConfig,
) -> Result<PipelineRunResult> {
    let pipeline_dir = target.repro_dir.join(".bdk-test").join("pipeline");
    std::fs::create_dir_all(&pipeline_dir).map_err(|source| EngineError::Io {
        path: pipeline_dir.clone(),
        source,
    })?;

    if !config.resume {
        clear_stage_files(&pipeline_dir)?;
    }

    let feedback_path = config
        .feedback_dir
        .join(format!("{}.json", target.repo.as_str()));

    let mut stages_executed = Vec::new();
    let mut stages_resumed = Vec::new();

    // Stage 1: recon. Cached downstream stages are only reusable for the exact same target.
    let mut cached_recon = try_load_stage(&pipeline_dir, PipelineStage::Recon, config.resume)?;
    if cached_recon
        .as_ref()
        .is_some_and(|cached: &ReconOutput| cached.target != *target)
        || (config.resume && cached_recon.is_none())
    {
        clear_stage_files(&pipeline_dir)?;
        cached_recon = None;
    }
    let recon: ReconOutput = if let Some(cached) = cached_recon {
        stages_resumed.push(PipelineStage::Recon);
        cached
    } else {
        let out = recon::run_recon(target, &feedback_path, config.offline).await?;
        save_stage(&pipeline_dir, PipelineStage::Recon, &out)?;
        stages_executed.push(PipelineStage::Recon);
        out
    };

    // Stage 2: hunt
    let hunt: HuntOutput =
        if let Some(cached) = try_load_stage(&pipeline_dir, PipelineStage::Hunt, config.resume)? {
            stages_resumed.push(PipelineStage::Hunt);
            cached
        } else {
            let out = hunt::run_hunt_with_providers(
                &recon,
                providers.hunt.clone(),
                &pipeline_dir,
                config.max_repair_turns,
            )
            .await?;
            save_stage(&pipeline_dir, PipelineStage::Hunt, &out)?;
            stages_executed.push(PipelineStage::Hunt);
            out
        };

    // Stage 3: validate
    let validate: ValidateOutput = if let Some(cached) =
        try_load_stage(&pipeline_dir, PipelineStage::Validate, config.resume)?
    {
        stages_resumed.push(PipelineStage::Validate);
        cached
    } else {
        let out = validate::run_validate(
            &recon,
            &hunt,
            providers.validate.as_ref(),
            &pipeline_dir,
            config.max_repair_turns,
        )
        .await?;
        save_stage(&pipeline_dir, PipelineStage::Validate, &out)?;
        stages_executed.push(PipelineStage::Validate);
        out
    };

    // Stage 4: draft
    let draft: DraftOutput =
        if let Some(cached) = try_load_stage(&pipeline_dir, PipelineStage::Draft, config.resume)? {
            stages_resumed.push(PipelineStage::Draft);
            cached
        } else {
            let out = draft::run_draft(&recon, &validate, &feedback_path, config.ai_slop)?;
            save_stage(&pipeline_dir, PipelineStage::Draft, &out)?;
            stages_executed.push(PipelineStage::Draft);
            out
        };

    Ok(PipelineRunResult {
        recon,
        hunt,
        validate,
        draft,
        stages_executed,
        stages_resumed,
    })
}

fn stage_path(pipeline_dir: &Path, stage: PipelineStage) -> PathBuf {
    pipeline_dir.join(format!("{}.json", stage.as_str()))
}

fn clear_stage_files(pipeline_dir: &Path) -> Result<()> {
    for stage in PipelineStage::ALL {
        let path = stage_path(pipeline_dir, stage);
        if path.exists() {
            std::fs::remove_file(&path).map_err(|source| EngineError::Io { path, source })?;
        }
    }
    Ok(())
}

fn try_load_stage<T: DeserializeOwned>(
    pipeline_dir: &Path,
    stage: PipelineStage,
    resume: bool,
) -> Result<Option<T>> {
    if !resume {
        return Ok(None);
    }

    let path = stage_path(pipeline_dir, stage);
    if !path.exists() {
        return Ok(None);
    }

    let raw = std::fs::read_to_string(&path).map_err(|source| EngineError::Io {
        path: path.clone(),
        source,
    })?;
    let parsed: T = serde_json::from_str(&raw)?;
    Ok(Some(parsed))
}

fn save_stage<T: Serialize>(pipeline_dir: &Path, stage: PipelineStage, value: &T) -> Result<()> {
    let path = stage_path(pipeline_dir, stage);
    let serialized = serde_json::to_string_pretty(value)?;
    let seq = STAGE_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let tmp_path = pipeline_dir.join(format!(".{}.json.tmp.{pid}.{seq}", stage.as_str()));

    std::fs::write(&tmp_path, serialized).map_err(|source| EngineError::Io {
        path: tmp_path.clone(),
        source,
    })?;

    if let Err(source) = std::fs::rename(&tmp_path, &path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(EngineError::Io { path, source });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{BdkRepo, FindingSeverity, ReviewAction, ValidationVerdict};
    use crate::feedback;
    use crate::provider::mock::MockProvider;
    use proptest::prelude::*;
    use serde_json::json;
    use tempfile::TempDir;

    fn build_mock_provider(
        severity: FindingSeverity,
        introduced_by_pr: bool,
        verdict: ValidationVerdict,
        suggestion: Option<&str>,
    ) -> Arc<MockProvider> {
        let sev_str = match severity {
            FindingSeverity::Blocking => "blocking",
            FindingSeverity::NonBlocking => "nonblocking",
            FindingSeverity::Informative => "informative",
        };
        let verdict_str = match verdict {
            ValidationVerdict::Confirmed => "confirmed",
            ValidationVerdict::Downgraded => "downgraded",
            ValidationVerdict::LikelyFalsePositive => "likely_false_positive",
            ValidationVerdict::NeedsReview => "needs_review",
            ValidationVerdict::SkippedReported => "skipped_reported",
        };

        let repro_reply = json!({
            "findings": [{
                "id": "R1",
                "title": "Potential integer overflow",
                "angle": "repro",
                "severity": sev_str,
                "location": { "file": "src/lib.rs", "start_line": 1, "end_line": 2 },
                "summary": "Addition can overflow on boundary input",
                "evidence": "line 1 uses + instead of checked_add",
                "introduced_by_pr": introduced_by_pr,
                "suggestion": suggestion
            }]
        });
        let empty_findings = json!({ "findings": [] });
        let validate_reply = json!({
            "validated": [{
                "finding_id": "R1",
                "verdict": verdict_str,
                "reason": "Checked against source file"
            }]
        });

        Arc::new(
            MockProvider::new("mock")
                .with_substring_response(
                    "Hunt Angle: repro",
                    format!("```json\n{repro_reply}\n```"),
                )
                .with_substring_response(
                    "Hunt Angle: static-idioms",
                    format!("```json\n{empty_findings}\n```"),
                )
                .with_substring_response(
                    "Hunt Angle: test-gaps",
                    format!("```json\n{empty_findings}\n```"),
                )
                .with_substring_response(
                    "Stage: validate",
                    format!("```json\n{validate_reply}\n```"),
                ),
        )
    }

    fn setup_worktree_and_target(base: &Path) -> PrTarget {
        let worktree = base.join("worktree");
        let src = worktree.join("src");
        std::fs::create_dir_all(&src).expect("mkdir src");
        std::fs::write(
            src.join("lib.rs"),
            "pub fn add(a: u64, b: u64) -> u64 {\n    a + b\n}\n",
        )
        .expect("write lib.rs");

        PrTarget {
            repo: BdkRepo::BdkWallet,
            pr_number: 611,
            pr_url: "https://github.com/bitcoindevkit/bdk_wallet/pull/611".to_string(),
            head_sha: "head999".to_string(),
            base_sha: "base111".to_string(),
            worktree_path: worktree,
            repro_dir: base.join("repro"),
        }
    }

    #[tokio::test]
    async fn clean_run_executes_all_stages_and_resume_skips_all() {
        let dir = TempDir::new().expect("tempdir");
        let target = setup_worktree_and_target(dir.path());
        let feedback_dir = dir.path().join("feedback");

        let config = PipelineConfig {
            resume: false,
            offline: true,
            max_repair_turns: 1,
            feedback_dir: feedback_dir.clone(),
            ai_slop: AiSlop::None,
        };

        let provider = build_mock_provider(
            FindingSeverity::Blocking,
            true,
            ValidationVerdict::Confirmed,
            Some("a.checked_add(b)"),
        );

        let first = run_pipeline(
            &target,
            Arc::clone(&provider) as Arc<dyn AgentProvider>,
            &config,
        )
        .await
        .expect("clean run should succeed");

        assert_eq!(first.stages_executed, PipelineStage::ALL.to_vec());
        assert!(first.stages_resumed.is_empty());
        assert_eq!(first.draft.action, ReviewAction::RequestChanges);
        assert_eq!(provider.call_count(), 4);

        // Resume with an empty provider (0 calls allowed) should skip all 4 stages.
        let resume_cfg = PipelineConfig {
            resume: true,
            ..config.clone()
        };
        let empty_provider = Arc::new(MockProvider::new("empty"));
        let resumed = run_pipeline(
            &target,
            Arc::clone(&empty_provider) as Arc<dyn AgentProvider>,
            &resume_cfg,
        )
        .await
        .expect("resume should succeed from cached stage JSONs");

        assert!(resumed.stages_executed.is_empty());
        assert_eq!(resumed.stages_resumed, PipelineStage::ALL.to_vec());
        assert_eq!(empty_provider.call_count(), 0);
        assert_eq!(resumed.validate, first.validate);
        assert_eq!(resumed.draft, first.draft);

        // Non-resume run clears stage JSONs but preserves feedback memory.
        let provider2 = build_mock_provider(
            FindingSeverity::Blocking,
            true,
            ValidationVerdict::Confirmed,
            Some("a.checked_add(b)"),
        );
        let rerun = run_pipeline(&target, provider2 as Arc<dyn AgentProvider>, &config)
            .await
            .expect("rerun should succeed");
        assert_eq!(rerun.stages_executed, PipelineStage::ALL.to_vec());
        assert_eq!(rerun.recon.previous_audited_sha.as_deref(), Some("head999"));

        let mem = feedback::load_feedback(&feedback_dir.join("bdk_wallet.json"), "bdk_wallet")
            .expect("feedback preserved");
        assert_eq!(
            mem.last_audited_commits.get(&611).map(String::as_str),
            Some("head999")
        );
    }

    fn arb_severity() -> impl Strategy<Value = FindingSeverity> {
        prop_oneof![
            Just(FindingSeverity::Blocking),
            Just(FindingSeverity::NonBlocking),
            Just(FindingSeverity::Informative),
        ]
    }

    fn arb_verdict() -> impl Strategy<Value = ValidationVerdict> {
        prop_oneof![
            Just(ValidationVerdict::Confirmed),
            Just(ValidationVerdict::Downgraded),
            Just(ValidationVerdict::LikelyFalsePositive),
            Just(ValidationVerdict::NeedsReview),
        ]
    }

    fn arb_ai_slop() -> impl Strategy<Value = AiSlop> {
        prop_oneof![
            Just(AiSlop::None),
            Just(AiSlop::Low),
            Just(AiSlop::Medium),
            Just(AiSlop::High),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]

        #[test]
        fn resume_after_failure_at_any_stage_matches_clean_run(
            fail_stage in 0usize..=3,
            severity in arb_severity(),
            introduced_by_pr in any::<bool>(),
            verdict in arb_verdict(),
            ai_slop in arb_ai_slop(),
            has_suggestion in any::<bool>(),
        ) {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");

            let suggestion = if has_suggestion { Some("a.checked_add(b)") } else { None };

            rt.block_on(async {
                let dir = TempDir::new().expect("tempdir");
                let target = setup_worktree_and_target(dir.path());
                let feedback_dir = dir.path().join("feedback");
                let feedback_file = feedback_dir.join("bdk_wallet.json");

                let clean_cfg = PipelineConfig {
                    resume: false,
                    offline: true,
                    max_repair_turns: 0,
                    feedback_dir: feedback_dir.clone(),
                    ai_slop,
                };

                // 1. Clean baseline run.
                let clean_provider = build_mock_provider(severity, introduced_by_pr, verdict, suggestion);
                let clean = run_pipeline(&target, clean_provider as Arc<dyn AgentProvider>, &clean_cfg)
                    .await
                    .expect("clean run");
                let clean_review = std::fs::read_to_string(&clean.draft.review_md_path).expect("read review");
                let clean_comments = std::fs::read_to_string(&clean.draft.comments_md_path).expect("read comments");

                // Reset feedback so the interrupted run starts from identical initial state.
                if feedback_file.exists() {
                    std::fs::remove_file(&feedback_file).expect("remove feedback");
                }
                if target.repro_dir.join("notes").exists() {
                    std::fs::remove_dir_all(target.repro_dir.join("notes")).expect("remove notes");
                }

                // 2. Inject failure at `fail_stage` (0=Recon, 1=Hunt, 2=Validate, 3=Draft).
                let failing_provider: Arc<dyn AgentProvider> = match fail_stage {
                    0 => {
                        // Make feedback_file a directory so Recon fails on load_feedback.
                        std::fs::create_dir_all(&feedback_file).expect("mkdir fault");
                        build_mock_provider(severity, introduced_by_pr, verdict, suggestion)
                    }
                    1 => Arc::new(
                        MockProvider::new("fail-hunt")
                            .with_substring_error("Hunt Angle: repro", "injected hunt failure")
                            .with_substring_response("Hunt Angle: static-idioms", "```json\n{\"findings\": []}\n```")
                            .with_substring_response("Hunt Angle: test-gaps", "```json\n{\"findings\": []}\n```"),
                    ),
                    2 => {
                        let p = build_mock_provider(severity, introduced_by_pr, verdict, suggestion);
                        // Replace validate with an error provider by constructing fresh with error on validate.
                        let _ = p;
                        let sev_str = match severity {
                            FindingSeverity::Blocking => "blocking",
                            FindingSeverity::NonBlocking => "nonblocking",
                            FindingSeverity::Informative => "informative",
                        };
                        let repro_reply = json!({
                            "findings": [{
                                "id": "R1",
                                "title": "Potential integer overflow",
                                "angle": "repro",
                                "severity": sev_str,
                                "location": { "file": "src/lib.rs", "start_line": 1, "end_line": 2 },
                                "summary": "Addition can overflow on boundary input",
                                "evidence": "line 1 uses + instead of checked_add",
                                "introduced_by_pr": introduced_by_pr,
                                "suggestion": suggestion
                            }]
                        });
                        Arc::new(
                            MockProvider::new("fail-validate")
                                .with_substring_response("Hunt Angle: repro", format!("```json\n{repro_reply}\n```"))
                                .with_substring_response("Hunt Angle: static-idioms", "```json\n{\"findings\": []}\n```")
                                .with_substring_response("Hunt Angle: test-gaps", "```json\n{\"findings\": []}\n```")
                                .with_substring_error("Stage: validate", "injected validate failure"),
                        )
                    }
                    3 => {
                        // Make `<repro_dir>/notes` a regular file so Draft fails on create_dir_all.
                        std::fs::create_dir_all(&target.repro_dir).expect("mkdir repro");
                        std::fs::write(target.repro_dir.join("notes"), "blocker").expect("write fault");
                        build_mock_provider(severity, introduced_by_pr, verdict, suggestion)
                    }
                    _ => unreachable!(),
                };

                let failed = run_pipeline(&target, failing_provider, &clean_cfg).await;
                assert!(failed.is_err(), "stage {fail_stage} should have failed");

                // Clear the injected filesystem faults before resuming.
                if fail_stage == 0 && feedback_file.is_dir() {
                    std::fs::remove_dir(&feedback_file).expect("rm fault dir");
                }
                if fail_stage == 3 && target.repro_dir.join("notes").is_file() {
                    std::fs::remove_file(target.repro_dir.join("notes")).expect("rm fault file");
                }

                // 3. Resume with `resume: true`.
                let resume_cfg = PipelineConfig {
                    resume: true,
                    ..clean_cfg
                };
                let resume_provider = build_mock_provider(severity, introduced_by_pr, verdict, suggestion);
                let resumed = run_pipeline(&target, resume_provider as Arc<dyn AgentProvider>, &resume_cfg)
                    .await
                    .expect("resumed run should succeed");

                assert_eq!(resumed.stages_resumed.len(), fail_stage);
                assert_eq!(resumed.stages_executed.len(), 4 - fail_stage);
                assert_eq!(resumed.validate, clean.validate);
                assert_eq!(resumed.draft, clean.draft);

                let resumed_review = std::fs::read_to_string(&resumed.draft.review_md_path).expect("read review");
                let resumed_comments = std::fs::read_to_string(&resumed.draft.comments_md_path).expect("read comments");
                assert_eq!(resumed_review, clean_review);
                assert_eq!(resumed_comments, clean_comments);
            });
        }
    }
}
