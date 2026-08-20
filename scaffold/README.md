# bdk-pr{{PR_NAME}}-repro

Reproduction test for BDK PR #{{PR_NAME}}. The target repository is recorded in
`bdk-test.json` as either `bdk_wallet` or `bdk`.

## What this tests

TODO: Describe what this PR changes and what the repro proves.

## Prerequisites

- [Docker](https://www.docker.com/) running
- [Nigiri](https://github.com/vulpemventures/nigiri) installed
- Rust + Cargo (for building bdk-cli from source)
- `jq`, `curl`, `bc`

## Dependencies

This repro uses the [bdk-test-toolset](https://github.com/bitcoindevkit/bdk-test-toolset). The toolset must be checked out as a sibling directory:

```
~/www/btc/
├── bdk-test-toolset/   # The toolset
├── bdk-pr{{PR_NAME}}-repro/    # This repo
├── bdk/                # bdk checkout
├── bdk_wallet/         # bdk_wallet checkout
└── bdk-cli/            # bdk-cli checkout
```

Override paths via environment variables or edit `repro.sh`:

```bash
export BDK_REPO=~/path/to/bdk
export BDK_WALLET_REPO=~/path/to/bdk_wallet
export BDK_CLI_REPO=~/path/to/bdk-cli
```

## Quick start

```bash
# Single command (setup + build + test)
bdk-test run

# Or step by step
source ../bdk-test-toolset/lib.sh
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
| `BDK_CLI_MODE` | `source` | `source`, `release`, or `binary` |
| `WALLET_NAME` | `pr{{PR_NAME}}` | Wallet name in bdk-cli |
| `BDK_REPO` | (from toolset config) | Path to bdk |
| `BDK_WALLET_REPO` | (from toolset config) | Path to bdk_wallet |
| `BDK_CLI_REPO` | (from toolset config) | Path to bdk-cli |

## License

MIT
