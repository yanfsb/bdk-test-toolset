# bdk-pr{{PR_NAME}}-repro

Reproduction test for BDK PR #{{PR_NAME}}. The target repository is recorded in
`bdk-test.json` as `bdk_wallet`, `bdk`, `bdk-tx`, or `bdk-cli`.

## What this tests

TODO: Describe what this PR changes and what the repro proves.

## Prerequisites

- A regtest backend (selected via `BDK_TEST_BACKEND=auto|bitcoind|nigiri`):
  - Local `bitcoind` + `bitcoin-cli` (no Docker required), **or**
  - [Docker](https://www.docker.com/) running with [Nigiri](https://github.com/vulpemventures/nigiri)
- Rust + Cargo (for building `bdk-cli` from source or running Rust repros)
- `jq` (and `curl` when using the Nigiri faucet or release downloads)

## Dependencies

This repro uses the [bdk-test-toolset](https://github.com/yanfsb/bdk-test-toolset). `repro.sh` locates `lib.sh` automatically via `BDK_TOOLSET_DIR`, a sibling `../bdk-test-toolset/`, or `../../bdk-test-toolset/` (for `repros/bdk-pr{{PR_NAME}}-repro/` layouts):

```
your_working_dir/
├── bdk-test-toolset/             # The toolset
├── repros/
│   └── bdk-pr{{PR_NAME}}-repro/  # This repro (or sibling to bdk-test-toolset/)
├── bdk/                          # bdk checkout
├── bdk_wallet/                   # bdk_wallet checkout
├── bdk-tx/                       # bdk-tx checkout
└── bdk-cli/                      # bdk-cli checkout
```

Override paths via environment variables, `bdk-test-toolset/config.local`, or at the top of `repro.sh`:

```bash
export BDK_REPO=/path/to/bdk
export BDK_WALLET_REPO=/path/to/bdk_wallet
export BDK_TX_REPO=/path/to/bdk-tx
export BDK_CLI_REPO=/path/to/bdk-cli
```

## Quick start

```bash
# Check environment and backend readiness
bdk-test doctor

# Single command (setup + build + test)
bdk-test run --report .bdk-test/run.json

# Or force local bitcoind without Docker
BDK_TEST_BACKEND=bitcoind bdk-test run

# Or step by step
source "${BDK_TOOLSET_DIR:-../bdk-test-toolset}/lib.sh"
nigiri_up
bdk_cli_ensure
bdk_wallet_init
bdk_wallet_fund
# ... your test logic ...

# Check status
bdk-test status

# Cleanup
bdk-test clean --purge
```

## Rust tests (if applicable)

```bash
cd rust-repro
set -a; source ../state.env; set +a
cargo run --release
```

## Configuration

| Variable | Default | Description |
|---|---|---|
| `BDK_TEST_BACKEND` | `auto` | Regtest backend: `auto`, `bitcoind`, or `nigiri` |
| `BDK_CLI_MODE` | `source` | `source`, `release`, or `binary` |
| `WALLET_NAME` | `pr{{PR_NAME}}` | Wallet name in `bdk-cli` |
| `BDK_REPO` | (from toolset config) | Path to `bdk` |
| `BDK_WALLET_REPO` | (from toolset config) | Path to `bdk_wallet` |
| `BDK_TX_REPO` | (from toolset config) | Path to `bdk-tx` |
| `BDK_CLI_REPO` | (from toolset config) | Path to `bdk-cli` |

## License

MIT
