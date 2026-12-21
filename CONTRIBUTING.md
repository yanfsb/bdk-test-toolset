# Contributing

Thanks for helping improve `bdk-test-toolset`. Open an issue or pull request on GitHub for bugs, ideas, and changes.

## Requirements

- Rust 1.89 or newer and Cargo
- Git
- `bitcoind` only for `examples/wallet-regtest` and tests that explicitly launch regtest

## Workspace checks

Run the same checks used by GitHub Actions:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The standalone real-wallet example is not part of the default workspace suite because it starts a disposable Bitcoin Core regtest node. Run it separately:

```bash
BITCOIND_EXE=/absolute/path/to/bitcoind \
  cargo test --manifest-path examples/wallet-regtest/rust-repro/Cargo.toml
```

`BITCOIND_EXE` may be omitted when `bitcoind` is on `PATH`. The example uses a temporary datadir, local-only RPC credentials, and a dynamically selected loopback port; it stops the child process after the test.

## Safety and review artifacts

`bdk-test run` executes code from a repro directory and is not a sandbox. Only run repros you trust, or use a disposable environment. Review-provider CLIs also run locally and may process repository data. The toolset never posts, approves, or requests changes on GitHub.

Do not commit local `.bdk-test/` reports, logs, or pipeline state, or machine-specific paths and credentials. Repro manifests and review notes should contain only the information needed to reproduce and audit the PR.
