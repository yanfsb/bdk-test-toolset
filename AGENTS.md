# AGENTS.md — bdk-test-toolset

## Architecture

- **3-crate Rust workspace** (Bash `bdk-test` and `lib.sh` have been retired):
  - `crates/bdk-review-engine`: staged multi-agent PR review pipeline (`recon` → parallel `hunt` → `skip-reported` + adversarial `validate` → `draft`), resumable artifacts under `.bdk-test/pipeline/`, per-repo cross-run memory (`feedback/<repo>.json`), deterministic `file:line` verifier, and TOML-configured CLI providers.
  - `crates/bdk-test-cli`: `bdk-test` binary (`doctor`, `new`, `checkout`, `run`, `verify`, `review`) with `--format text|json` and legacy `repro.sh` fallback in `run`.
  - `crates/bdk-test-utils`: Rust regtest harness (`TestenvHarness` backed by `bdk_testenv` with custom `bitcoind::Conf` support, plus `CliRunner` for `bdk-cli` repros).
- **Never mutates user checkouts.** `bdk-test checkout <repo> <pr>` fetches `pull/<pr>/head` from the auto-detected `bitcoindevkit/*` remote (or `--remote`) into a detached worktree without touching existing branches.
- **Read-only hunt isolation.** Built-in `codex` and `codex-daybreak` presets pass `--sandbox read-only --skip-git-repo-check` so parallel hunters never dirty the shared worktree.

## Key commands

```bash
# Workspace validation (mirrors CI)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Build CLI binary
cargo build -p bdk-test-cli

# Check dependencies and repo paths
./target/debug/bdk-test doctor --format json

# Scaffold, checkout, review, run, and verify a PR repro
./target/debug/bdk-test new bdk_wallet 500
BDK_WALLET_REPO=/path/to/bdk_wallet \
  ./target/debug/bdk-test --repro-dir reviews/bdk_wallet-pr500 checkout bdk_wallet 500
./target/debug/bdk-test --repro-dir reviews/bdk_wallet-pr500 \
  review bdk_wallet 500 --provider codex-daybreak \
  --worktree reviews/bdk_wallet-pr500/.worktrees/bdk_wallet-pr500
./target/debug/bdk-test --repro-dir reviews/bdk_wallet-pr500 \
  run --report reviews/bdk_wallet-pr500/.bdk-test/run.json
./target/debug/bdk-test --repro-dir reviews/bdk_wallet-pr500 \
  verify --require-run-report --format json
```

## Critical conventions

- **Provider `stdin` handling (`provider/cli.rs`)**: ignore `io::ErrorKind::BrokenPipe` on `stdin.write_all` so fast-failing child processes report `CommandFailed` with their real exit code and `stderr`.
- **`skip-reported` (`verify.rs` + `pipeline/validate.rs`)**: two-band Jaccard similarity (`>= 0.60` confident duplicate, `0.20..0.60` fail-open to the validation agent with `possible_related_issue`). Never auto-drop findings on incidental 2-token domain overlap.
- **GitHub suggestion fences (`pipeline/draft.rs`)**: only wrap `suggestion` in ```` ```suggestion ```` when `looks_like_code_suggestion` holds; render prose recommendations as plain text so GitHub's "Commit suggestion" never corrupts a file.
- **Deterministic `file:line` gate**: unverified or out-of-bounds `file:line` references must never be emitted as `Confirmed`.
- **Keep `bdk-test-cli` decoupled from `bdk_testenv`**: `bdk-test-cli` must compile and pass all tests without `bitcoind` or `bdk_testenv` as a build dependency.

## Repro artifact layout

- `reviews/<repo>-pr<N>/bdk-test.json`: versioned, non-secret repro manifest (`schema_version`, `repository`, `pr_number`, `pr_url`, `ai_slop`).
- `reviews/<repo>-pr<N>/rust-repro/`: Rust reproduction crate (executed by `bdk-test run`).
- `reviews/<repo>-pr<N>/notes/pr-<N>-review.md`: internal evidence, tracing, `## Code & style (BDK conventions)`, and `AI slop:` rating.
- `reviews/<repo>-pr<N>/notes/pr-<N>-comments.md`: candidate upstream comment text only.
- `reviews/<repo>-pr<N>/.bdk-test/`: runtime artifacts (`run.json`, `pipeline/`, `feedback/`), gitignored.
