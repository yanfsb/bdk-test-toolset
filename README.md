# bdk-test-toolset

Rust workspace, CLI (`bdk-test`), regtest test harness (`bdk-test-utils`), and multi-agent PR review engine (`bdk-review-engine`) for Bitcoin Dev Kit repositories (`bdk_wallet`, `bdk`, `bdk-tx`, `bdk-cli`).

## Quick start

```bash
# Build the CLI
cargo build --release -p bdk-test-cli

# Check dependencies and detected repo paths
./target/release/bdk-test doctor --format json

# Scaffold a PR repro into reviews/<repo>-pr<N>/
./target/release/bdk-test new bdk_wallet 500

# Isolate the PR head in a detached worktree (auto-detects bitcoindevkit/* remote)
BDK_WALLET_REPO=../bdk_wallet \
  ./target/release/bdk-test --repro-dir reviews/bdk_wallet-pr500 checkout bdk_wallet 500

# Run the staged multi-agent review pipeline (optional)
./target/release/bdk-test --repro-dir reviews/bdk_wallet-pr500 \
  review bdk_wallet 500 \
  --provider codex-daybreak \
  --worktree reviews/bdk_wallet-pr500/.worktrees/bdk_wallet-pr500

# Run the repro and verify the exit gate
./target/release/bdk-test --repro-dir reviews/bdk_wallet-pr500 \
  run --report reviews/bdk_wallet-pr500/.bdk-test/run.json
./target/release/bdk-test --repro-dir reviews/bdk_wallet-pr500 \
  verify --require-run-report --format json
```

## Workspace layout

```text
bdk-test-toolset/
├── Cargo.toml                     # Cargo workspace root
├── crates/
│   ├── bdk-review-engine/         # 4-stage multi-agent review pipeline
│   ├── bdk-test-cli/              # `bdk-test` binary (clap + JSON/text output)
│   └── bdk-test-utils/            # Rust regtest harness (`TestenvHarness` + `CliRunner`)
├── skills/
│   └── bdk-pr-review/SKILL.md     # Agent-neutral BDK PR review workflow
├── docs/                          # Authoring and automation reference
└── .github/workflows/ci.yml       # fmt, clippy (-D warnings), workspace tests
```

## CLI reference

All subcommands accept `--repro-dir <PATH>` (default `.`) and `--format text|json` (default `text`).

```bash
# Environment readiness and repo path detection
bdk-test doctor [--format json]

# Scaffold reviews/<repo>-pr<N>/ (Rust repro + bdk-test.json + notes/)
bdk-test new <repo> <pr> [--dir <path>]

# Fetch pull/<pr>/head into a detached worktree without mutating your main checkout
bdk-test checkout <repo> <pr> [--worktree <path>] [--remote <name>]

# Run Rust repro (`rust-repro/Cargo.toml`) or legacy `repro.sh` fallback and emit v2 run.json
bdk-test --repro-dir <path> run --report <path>/.bdk-test/run.json

# Deterministic exit gate (manifest, notes, AI-slop consistency, run.json)
bdk-test --repro-dir <path> verify [--require-run-report] [--format json]

# Staged multi-agent PR review pipeline
bdk-test --repro-dir <path> review <repo> <pr> \
  [--provider claude|opencode|codex|codex-daybreak|cursor-agent|mock] \
  [--provider-config <providers.toml>] \
  [--worktree <path>] [--resume] [--offline]
```

Supported `<repo>` targets: `bdk_wallet`, `bdk`, `bdk-tx`, `bdk-cli`.

## Multi-agent review pipeline (`bdk-review-engine`)

`bdk-test review` executes four resumable stages persisted under `<repro_dir>/.bdk-test/pipeline/`:

1. **`recon`** — collects `git diff` stat/files, PR description (`pr_body`), existing review comments, open issues (via `gh`, skipped with `--offline`), and per-repo cross-run memory (`feedback/<repo>.json`).
2. **`hunt`** — fans out three read-only angles in parallel (`repro`, `static-idioms`, `test-gaps`), validates structured JSON responses with bounded repair turns, and deduplicates findings.
3. **`validate`** — runs two-band Jaccard `skip-reported` (`>= 0.60` auto-skipped, `0.20..0.60` fail-open to the validator), deterministically verifies `file:line` references against the worktree, and runs an independent adversarial validation pass.
4. **`draft`** — calibrates the final action (`tACK`, `Comment`, or `Request changes`), renders `notes/pr-<N>-review.md` and `notes/pr-<N>-comments.md` (guarding GitHub ```` ```suggestion ```` blocks so prose is never emitted as a code patch), updates `bdk-test.json`, and records the audit in `feedback/<repo>.json`.

### Custom providers (`--provider-config`)

Define or override CLI providers in a TOML file:

```toml
[providers.my-agent]
command = "codex"
args = ["exec", "--skip-git-repo-check", "--sandbox", "read-only", "-"]
timeout_secs = 360
max_repair_turns = 2
```

## Rust repro harness (`bdk-test-utils`)

- **`TestenvHarness`** (default `bdk_testenv` feature): spins up an isolated regtest `bitcoind` via `bdk_testenv`, supporting custom `bitcoind::Conf` flags and `BITCOIND_EXE`.
- **`CliRunner`**: runs `bdk-cli` commands with structured stdout/stderr/JSON capture and negative-assertion helpers (`expect_fail`).

## Environment variables

| Variable | Purpose |
|---|---|
| `BDK_WALLET_REPO`, `BDK_REPO`, `BDK_TX_REPO`, `BDK_CLI_REPO` | Paths to local BDK checkouts (never mutated) |
| `BDK_REPRO_DIR` | Default `--repro-dir` |
| `BDK_TEST_FORMAT` | Default `--format` (`text` or `json`) |
| `BITCOIND_EXE` | Optional pre-installed `bitcoind` binary for `bdk-test-utils` |

## Development & checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## License

[MIT](LICENSE)
