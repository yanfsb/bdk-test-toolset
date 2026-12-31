# AGENTS.md — bdk-test-toolset

## Architecture

- **Three-crate Rust workspace**:
  - `crates/bdk-review-engine`: staged PR review pipeline (`recon` → parallel `hunt` → validation → draft), resumable artifacts under `.bdk-test/pipeline/`, cross-run feedback, deterministic `file:line` verification, and TOML-configured CLI providers.
  - `crates/bdk-test-cli`: `bdk-test` binary (`doctor`, `new`, `checkout`, `run`, `verify`, `review`), text/JSON output, and legacy `repro.sh` fallback in `run`.
  - `crates/bdk-test-utils`: regtest harness (`RegtestHarness`, optional `TestenvHarness`) and `bdk-cli` helpers.
- `examples/wallet-regtest` is a standalone integration-test package. It is deliberately not in the default workspace because it starts a disposable local `bitcoind` process.
- The workspace MSRV is Rust 1.89. Keep package metadata and generated repro manifests consistent with `Cargo.toml`.
- **Never reset or switch branches in a user's existing BDK checkout.** `bdk-test checkout <repo> <pr>` fetches a PR head into a detached worktree.
- Built-in `codex` and `codex-daybreak` hunt providers use read-only Codex sandboxes. The built-in `grok` preset uses `--permission-mode dontAsk` and `--sandbox read-only`. External providers are still user-configured local programs and must be reviewed before use.

## Key commands

```bash
# Workspace checks (also used in CI)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Build and inspect the CLI
cargo build -p bdk-test-cli
./target/debug/bdk-test doctor --format json
./target/debug/bdk-test --help

# Run the real-wallet example separately (requires Bitcoin Core)
BITCOIND_EXE=/absolute/path/to/bitcoind \
  cargo test --manifest-path examples/wallet-regtest/rust-repro/Cargo.toml
```

## Review base and cache invariants

- Online `review` obtains `baseRefName` and `baseRefOid` from `gh pr view`, then diffs the PR head against `git merge-base <head> <base>`. Fetch the base branch from the upstream BDK repository if the base object is absent locally.
- Offline `review` requires `--base-sha <locally available commit>`; never substitute `HEAD~1` or `HEAD` as a guessed base.
- `--resume` may reuse pipeline stages only when the cached `PrTarget` exactly matches the requested target. If base, head, worktree, repo, PR number, or repro directory differs, clear all cached stages and start fresh.
- Keep the PR-review CLI decoupled from `bdk_testenv`; it must build and pass workspace tests without a running node.

## Critical conventions

- Provider stdin handling (`provider/cli.rs`): ignore `io::ErrorKind::BrokenPipe` on `stdin.write_all` so fast-failing children report their actual exit code and stderr.
- `skip-reported` uses two-band Jaccard similarity: `>= 0.60` confident duplicate, `0.20..0.60` fail-open to validation, and `< 0.20` distinct. Never auto-drop findings on incidental two-token domain overlap.
- GitHub suggestion fences in `pipeline/draft.rs`: use ```` ```suggestion ```` only for literal drop-in code patches; render prose recommendations as plain text.
- Deterministic `file:line` gate: unverified or out-of-bounds references must never be emitted as `Confirmed`.
- `bdk-test run` executes user repro code and is not a sandbox. Never publish a review or post to GitHub from this toolset.

## Repro artifact layout

- `reviews/<repo>-pr<N>/bdk-test.json`: versioned, non-secret repro metadata.
- `reviews/<repo>-pr<N>/rust-repro/`: standalone Rust repro crate; replace the generated failing TODO test before use.
- `reviews/<repo>-pr<N>/notes/pr-<N>-review.md`: evidence, findings, `## Code & style`, and AI-slop notes.
- `reviews/<repo>-pr<N>/notes/pr-<N>-comments.md`: candidate comment text only.
- `reviews/<repo>-pr<N>/.bdk-test/`: local reports, logs, pipeline artifacts, and feedback; never commit it.
