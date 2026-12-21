# bdk-test-toolset

A Rust workspace for reproducing and reviewing Bitcoin Dev Kit pull requests. It provides the `bdk-test` CLI, a regtest harness for wallet tests, and an optional staged multi-agent review engine. The tool is community-maintained and is not an official BDK project.

## Quick start

### Requirements

- Rust **1.89 or newer** and Cargo
- Git
- For the included regtest example, Bitcoin Core `bitcoind` on `PATH` or at `BITCOIND_EXE`

The CLI and workspace tests do not need a running Bitcoin node. The example starts its own disposable regtest node and stops it when the test finishes. It uses no Docker, Electrum server, GitHub credentials, or AI provider.

### Clone and run a real wallet test

```bash
git clone https://github.com/yanfsb/bdk-test-toolset.git
cd bdk-test-toolset

rustc --version # 1.89 or newer
cargo build --release -p bdk-test-cli

# Optional when bitcoind is not on PATH:
export BITCOIND_EXE=/absolute/path/to/bitcoind

./target/release/bdk-test \
  --repro-dir examples/wallet-regtest \
  run --report examples/wallet-regtest/.bdk-test/run.json
```

The example pins `bdk_wallet` 3.2.1, starts a local regtest node, creates a deterministic test wallet, sends it 1 BTC, mines a confirmation, and asserts the confirmed balance. `run` executes its `rust-repro/Cargo.toml` and writes a schema-v2 report. Reports contain local paths and are ignored by Git; do not publish them without reviewing their contents.

You can run the example directly, without building the CLI first:

```bash
BITCOIND_EXE=/absolute/path/to/bitcoind \
  cargo test --manifest-path examples/wallet-regtest/rust-repro/Cargo.toml
```

Sample result (selected fields; local paths and timestamps omitted):

```json
{
  "schema_version": 2,
  "backend_strategy": "rust-repro",
  "status": "passed",
  "exit_code": 0
}
```

## Reproduce a BDK pull request

Build or install `bdk-test`, then point it at an existing BDK checkout. The checkout command fetches the PR head into a detached worktree; it does not switch or reset the existing checkout.

```bash
./target/release/bdk-test new bdk_wallet 611
BDK_WALLET_REPO=/path/to/bdk_wallet \
  ./target/release/bdk-test \
  --repro-dir reviews/bdk_wallet-pr611 \
  checkout bdk_wallet 611
```

`new` creates the manifest, notes, and a Rust repro template. The generated test deliberately fails with a TODO until you replace it with a PR-specific regression test. Review generated files before committing them.

## Optional multi-agent review

`review` runs `recon` → parallel `hunt` → `validate` → `draft`. It can use a supported local agent CLI or a custom provider configuration. The review pipeline is optional; ordinary repros do not require an agent.

The v2 of this toolset was inspired by [fee1dead](https://github.com/erickcestari/fee1dead), created by [Erick Cestari](https://github.com/erickcestari). Thanks for the inspiration and for sharing your work.

```bash
./target/release/bdk-test \
  --repro-dir reviews/bdk_wallet-pr611 \
  review bdk_wallet 611 \
  --provider codex-daybreak \
  --worktree reviews/bdk_wallet-pr611/.worktrees/bdk_wallet-pr611
```

By default, the CLI reads the PR's base branch from GitHub and diffs from its merge base. Offline reviews must supply a base commit that exists locally:

```bash
./target/release/bdk-test \
  --repro-dir reviews/bdk_wallet-pr611 \
  review bdk_wallet 611 --provider mock --offline \
  --base-sha <local-base-commit>
```

Review providers execute local programs and may process repository data. Review their permissions and output; the tool does not post comments or submit reviews to GitHub.

## Workspace

```text
crates/
├── bdk-review-engine/  # staged review, validation, and draft generation
├── bdk-test-cli/       # `bdk-test` commands and JSON/text output
└── bdk-test-utils/     # regtest harness and CLI helpers
examples/
└── wallet-regtest/     # standalone, real BDK wallet integration test
skills/
└── bdk-pr-review/      # agent-neutral review workflow
```

The standalone regtest example is intentionally outside the default workspace test suite because it launches `bitcoind`.

## CLI commands

```text
bdk-test doctor
bdk-test new <repo> <pr> [--dir <path>]
bdk-test checkout <repo> <pr> [--worktree <path>] [--remote <name>]
bdk-test [--repro-dir <path>] run [--report <path>] [-- <args>...]
bdk-test [--repro-dir <path>] verify [--require-run-report]
bdk-test [--repro-dir <path>] review <repo> <pr> [options]
```

All commands accept `--format text|json`. Supported repositories are `bdk_wallet`, `bdk`, `bdk-tx`, and `bdk-cli`. `run` executes a repro's `rust-repro/Cargo.toml`; it retains a legacy `repro.sh` fallback for existing repros.

See [Repro authoring](docs/authoring.md) and the [automation contract](docs/automation.md) for details.

## Development

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Optional integration example; needs bitcoind
BITCOIND_EXE=/absolute/path/to/bitcoind \
  cargo test --manifest-path examples/wallet-regtest/rust-repro/Cargo.toml
```

## License

[MIT](LICENSE)
