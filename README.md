# bdk-test-toolset

CLI and regtest harness for reproducing and reviewing Bitcoin Dev Kit pull requests (`bdk_wallet`, `bdk`, `bdk-tx`, `bdk-cli`), with an optional multi-agent review pipeline. Community-maintained, not an official BDK project.

## Requirements

- Rust 1.89+ and Cargo
- Git
- `bitcoind` on `PATH` or via `BITCOIND_EXE` (only for regtest repros)

## Quick start

```bash
git clone https://github.com/yanfsb/bdk-test-toolset.git
cd bdk-test-toolset
cargo build --release -p bdk-test-cli
```

Try the included `bdk_wallet` regtest example:

```bash
BITCOIND_EXE=/absolute/path/to/bitcoind \
  ./target/release/bdk-test --repro-dir examples/wallet-regtest run
```

## Usage

```bash
# Scaffold and check out a PR into a detached worktree
bdk-test new bdk_wallet 611
BDK_WALLET_REPO=/path/to/bdk_wallet \
  bdk-test --repro-dir reviews/bdk_wallet-pr611 checkout bdk_wallet 611

# Replace the generated TODO test in rust-repro/, then run and verify
bdk-test --repro-dir reviews/bdk_wallet-pr611 run --report reviews/bdk_wallet-pr611/.bdk-test/run.json
bdk-test --repro-dir reviews/bdk_wallet-pr611 verify --require-run-report

# Optional staged review (never posts to GitHub)
bdk-test --repro-dir reviews/bdk_wallet-pr611 review bdk_wallet 611 --provider codex-daybreak
```

See [docs/authoring.md](docs/authoring.md) for the full repro workflow (including offline reviews), [docs/automation.md](docs/automation.md) for CLI flags, JSON output, and side effects, and [docs/review.md](docs/review.md) for review providers, including the `grok` preset.

## Workspace

- `crates/bdk-test-cli` - `bdk-test` CLI
- `crates/bdk-review-engine` - staged review pipeline (`recon` -> `hunt` -> `validate` -> `draft`)
- `crates/bdk-test-utils` - regtest harness and `bdk-cli` helpers
- `examples/wallet-regtest` - standalone `bdk_wallet` regtest test (outside `cargo test --workspace`)
- `skills/bdk-pr-review` - review workflow skill

## Checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Credits

This v2 was inspired by [fee1dead](https://github.com/erickcestari/fee1dead) by [Erick Cestari](https://github.com/erickcestari).

## License

[MIT](LICENSE)
