use crate::context::AppContext;
use crate::error::CliError;
use crate::handlers::AppCommand;
use crate::output::CommandOutput;
use async_trait::async_trait;
use bdk_review_engine::domain::{AiSlop, BdkRepo, ReproManifest};
use clap::Args;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Args)]
pub struct NewCmd {
    /// Target BDK repository (bdk_wallet, bdk, bdk-tx, bdk-cli).
    pub repo: String,

    /// Upstream pull request number.
    pub pr: u64,

    /// Destination directory (defaults to reviews/<repo>-pr<N>).
    #[arg(long)]
    pub dir: Option<PathBuf>,
}

#[async_trait]
impl AppCommand for NewCmd {
    async fn execute(&self, ctx: &AppContext) -> Result<CommandOutput, CliError> {
        if self.pr == 0 {
            return Err(CliError::InvalidArgument(
                "pr number must be greater than 0".to_string(),
            ));
        }

        let bdk_repo = BdkRepo::parse_repo(&self.repo).ok_or_else(|| CliError::InvalidRepo {
            repo: self.repo.clone(),
        })?;

        let target_dir = match &self.dir {
            Some(dir) => ctx.resolve_from_cwd(dir),
            None => ctx
                .cwd
                .join("reviews")
                .join(format!("{}-pr{}", bdk_repo.as_str(), self.pr)),
        };

        ensure_target_available(&target_dir)?;

        let notes_dir = target_dir.join("notes");
        let rust_src_dir = target_dir.join("rust-repro").join("src");
        fs::create_dir_all(&notes_dir)?;
        fs::create_dir_all(&rust_src_dir)?;

        let pr_url = format!(
            "https://github.com/{}/pull/{}",
            bdk_repo.github_slug(),
            self.pr
        );
        let manifest = ReproManifest {
            schema_version: 1,
            repository: bdk_repo.as_str().to_string(),
            pr_number: self.pr,
            pr_url: pr_url.clone(),
            wallet_name: None,
            ai_slop: Some(AiSlop::Low),
        };

        let manifest_path = target_dir.join("bdk-test.json");
        let readme_path = target_dir.join("README.md");
        let review_notes_path = notes_dir.join(format!("pr-{}-review.md", self.pr));
        let comments_notes_path = notes_dir.join(format!("pr-{}-comments.md", self.pr));
        let cargo_toml_path = target_dir.join("rust-repro").join("Cargo.toml");
        let main_rs_path = rust_src_dir.join("main.rs");
        let gitignore_path = target_dir.join(".gitignore");

        fs::write(
            &manifest_path,
            format!("{}\n", serde_json::to_string_pretty(&manifest)?),
        )?;
        fs::write(&readme_path, render_readme(bdk_repo, self.pr, &pr_url))?;
        fs::write(
            &review_notes_path,
            render_review_notes(bdk_repo, self.pr, &pr_url),
        )?;
        fs::write(
            &comments_notes_path,
            render_comments_notes(bdk_repo, self.pr, &pr_url),
        )?;
        fs::write(&cargo_toml_path, render_cargo_toml(bdk_repo, self.pr))?;
        fs::write(&main_rs_path, render_main_rs(bdk_repo, self.pr))?;
        fs::write(
            &gitignore_path,
            ".bdk-test/\n.worktrees/\nrust-repro/target/\n",
        )?;

        let created_files = vec![
            manifest_path.display().to_string(),
            readme_path.display().to_string(),
            review_notes_path.display().to_string(),
            comments_notes_path.display().to_string(),
            cargo_toml_path.display().to_string(),
            main_rs_path.display().to_string(),
            gitignore_path.display().to_string(),
        ];

        let text = format!(
            "Scaffolded {} PR {} repro at {}\n  - bdk-test.json\n  - README.md\n  - notes/pr-{}-review.md\n  - notes/pr-{}-comments.md\n  - rust-repro/Cargo.toml\n  - rust-repro/src/main.rs\n  - .gitignore",
            bdk_repo.as_str(),
            self.pr,
            target_dir.display(),
            self.pr,
            self.pr,
        );

        let payload = json!({
            "status": "created",
            "repo": bdk_repo.as_str(),
            "pr_number": self.pr,
            "pr_url": pr_url,
            "rust": true,
            "repro_dir": target_dir.display().to_string(),
            "files": created_files,
        });

        Ok(CommandOutput::ok(text, payload))
    }
}

fn ensure_target_available(target_dir: &Path) -> Result<(), CliError> {
    if target_dir.exists() {
        let mut entries = fs::read_dir(target_dir)?;
        if entries.next().is_some() {
            return Err(CliError::TargetAlreadyExists {
                path: target_dir.to_path_buf(),
            });
        }
    }
    Ok(())
}

fn render_readme(repo: BdkRepo, pr: u64, pr_url: &str) -> String {
    format!(
        "# {} PR {} Reproduction\n\n\
         - PR: {pr_url}\n\
         - Replace the failing TODO test in `rust-repro/src/main.rs` with a PR-specific assertion.\n\
         - Run: `bdk-test --repro-dir . run --report .bdk-test/run.json`\n\
         - Verify: `bdk-test --repro-dir . verify --require-run-report --format json`\n",
        repo.as_str(),
        pr
    )
}

fn render_review_notes(repo: BdkRepo, pr: u64, pr_url: &str) -> String {
    format!(
        "# Review notes — {} PR {pr}\n\n\
         ## Identification\n\n\
         - PR: {pr_url}\n\
         - AI slop: low\n\
         - Verdict: pending\n\n\
         ## Diff summary\n\n\
         - TBD\n\n\
         ## Findings\n\n\
         - None recorded yet.\n\n\
         ## Code & style (BDK conventions)\n\n\
         - Idiomatic Rust / error handling (`Result` + `?`, no production `unwrap`/`expect`): pending\n\
         - Public API & docs (rustdoc, intra-doc links, minimal visibility): pending\n\
         - Feature gates & portability (`no_std`, `std`, optional backends): pending\n\
         - Test style & determinism: pending\n\n\
         ## AI-slop signal\n\n\
         - Rating: `low`\n\
         - Observed indicators: none observed yet.\n\n\
         ## Validation\n\n\
         - Run report: `.bdk-test/run.json`\n",
        repo.as_str()
    )
}

fn render_comments_notes(repo: BdkRepo, pr: u64, pr_url: &str) -> String {
    format!(
        "# Candidate review comments — {} PR {pr}\n\n\
         PR: {pr_url}\n\n\
         <!-- Draft upstream comments here before human publication. -->\n",
        repo.as_str()
    )
}

fn render_cargo_toml(repo: BdkRepo, pr: u64) -> String {
    let crate_name = format!("repro-{}-pr-{pr}", repo.as_str().replace('_', "-"));
    format!(
        "[workspace]\n\n\
         [package]\n\
         name = \"{crate_name}\"\n\
         version = \"0.1.0\"\n\
         edition = \"2021\"\n\
         rust-version = \"1.89\"\n\n\
         [dependencies]\n"
    )
}

fn render_main_rs(repo: BdkRepo, pr: u64) -> String {
    format!(
        "fn main() {{\n\
             println!(\"Repro scaffold for {} PR {pr}\");\n\
         }}\n\n\
         #[cfg(test)]\n\
         mod tests {{\n\
             #[test]\n\
             fn implement_pr_specific_regression_test() {{\n\
                 panic!(\"TODO: replace this with a regression test for PR {pr}\");\n\
             }}\n\
         }}\n",
        repo.as_str()
    )
}
