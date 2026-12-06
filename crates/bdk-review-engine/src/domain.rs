use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Supported upstream BDK repositories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BdkRepo {
    #[serde(rename = "bdk_wallet")]
    BdkWallet,
    Bdk,
    BdkTx,
    BdkCli,
}

impl BdkRepo {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::BdkWallet => "bdk_wallet",
            Self::Bdk => "bdk",
            Self::BdkTx => "bdk-tx",
            Self::BdkCli => "bdk-cli",
        }
    }

    pub fn github_slug(&self) -> String {
        format!("bitcoindevkit/{}", self.as_str())
    }

    pub fn parse_repo(s: &str) -> Option<Self> {
        match s {
            "bdk_wallet" | "bdk-wallet" => Some(Self::BdkWallet),
            "bdk" => Some(Self::Bdk),
            "bdk-tx" | "bdk_tx" => Some(Self::BdkTx),
            "bdk-cli" | "bdk_cli" => Some(Self::BdkCli),
            _ => None,
        }
    }
}

impl std::fmt::Display for BdkRepo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Target PR metadata for a review run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrTarget {
    pub repo: BdkRepo,
    pub pr_number: u64,
    pub pr_url: String,
    pub head_sha: String,
    pub base_sha: String,
    pub worktree_path: PathBuf,
    pub repro_dir: PathBuf,
}

/// AI-slop rating required by `bdk-reviews` contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiSlop {
    None,
    Low,
    Medium,
    High,
}

impl AiSlop {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" => Some(Self::None),
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            _ => None,
        }
    }
}

impl std::fmt::Display for AiSlop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Manifest stored in `<repro_dir>/bdk-test.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReproManifest {
    pub schema_version: u32,
    pub repository: String,
    pub pr_number: u64,
    pub pr_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallet_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_slop: Option<AiSlop>,
}

/// Checkout status entry inside `RunReportV2`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckoutStatus {
    pub path: String,
    pub present: bool,
    pub sha: Option<String>,
    pub dirty: Option<bool>,
}

/// Build info entry inside `RunReportV2`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildInfo {
    pub wallet_sha: String,
    pub cli_sha: String,
}

/// Schema v2 run report written to `<repro_dir>/.bdk-test/run.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunReportV2 {
    pub schema_version: u32,
    pub command: String,
    pub repro_dir: String,
    pub toolset_version: String,
    pub backend: String,
    pub backend_strategy: String,
    pub build: BuildInfo,
    pub script: String,
    pub argv: Vec<String>,
    pub log_path: Option<String>,
    pub status: String,
    pub exit_code: i32,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub duration_seconds: u64,
    pub checkouts: BTreeMap<String, CheckoutStatus>,
}

/// Severity of a PR review finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FindingSeverity {
    Blocking,
    NonBlocking,
    Informative,
}

/// Which hunt angle produced a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HuntAngle {
    Repro,
    StaticIdioms,
    TestGaps,
}

impl HuntAngle {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Repro => "repro",
            Self::StaticIdioms => "static-idioms",
            Self::TestGaps => "test-gaps",
        }
    }
}

/// Line range reference in a file (1-indexed, inclusive).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileLineRef {
    pub file: String,
    pub start_line: usize,
    pub end_line: usize,
}

/// A candidate finding emitted by a `hunt` agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub id: String,
    pub title: String,
    pub angle: HuntAngle,
    pub severity: FindingSeverity,
    pub location: Option<FileLineRef>,
    pub summary: String,
    pub evidence: String,
    pub introduced_by_pr: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

/// Validation verdict produced by the independent `validate` stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValidationVerdict {
    Confirmed,
    Downgraded,
    LikelyFalsePositive,
    NeedsReview,
    SkippedReported,
}

/// Validated finding combining the original finding with validation results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidatedFinding {
    pub finding: Finding,
    pub verdict: ValidationVerdict,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_issue_url: Option<String>,
    pub file_line_verified: bool,
}

/// Open issue summary collected in `recon` for `skip-reported`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenIssue {
    pub number: u64,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub keywords: Vec<String>,
}

/// Existing PR review comment collected in `recon`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExistingComment {
    pub author: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

/// Output of stage 1 (`recon`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconOutput {
    pub target: PrTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_body: Option<String>,
    pub changed_files: Vec<String>,
    pub diff_summary: String,
    pub existing_comments: Vec<ExistingComment>,
    pub open_issues: Vec<OpenIssue>,
    pub settled_claims: Vec<SettledClaim>,
    pub previous_audited_sha: Option<String>,
}

/// Output of stage 2 (`hunt`, aggregated across angles).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HuntOutput {
    pub findings: Vec<Finding>,
    pub duplicates_dropped: usize,
}

/// Output of stage 3 (`validate` + `skip-reported`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidateOutput {
    pub validated: Vec<ValidatedFinding>,
}

/// Final review action calibrated from validated findings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewAction {
    Tack,
    Comment,
    RequestChanges,
}

/// Output of stage 4 (`draft`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftOutput {
    pub action: ReviewAction,
    pub ai_slop: AiSlop,
    pub review_md_path: PathBuf,
    pub comments_md_path: PathBuf,
}

/// A settled claim persisted across runs in `feedback/<repo>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettledClaim {
    pub claim: String,
    pub resolution: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_url: Option<String>,
    pub recorded_at: DateTime<Utc>,
}

/// Lightweight per-repo cross-run memory (`feedback/<repo>.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackMemory {
    pub repo: String,
    pub last_audited_commits: BTreeMap<u64, String>,
    pub settled_claims: Vec<SettledClaim>,
}

/// Pipeline stages in execution order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PipelineStage {
    Recon,
    Hunt,
    Validate,
    Draft,
}

impl PipelineStage {
    pub const ALL: [Self; 4] = [Self::Recon, Self::Hunt, Self::Validate, Self::Draft];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Recon => "recon",
            Self::Hunt => "hunt",
            Self::Validate => "validate",
            Self::Draft => "draft",
        }
    }
}
