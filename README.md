# bdk-test-toolset

Reusable testing toolkit for creating and running BDK PR reproduction tests.

**Pattern:** PR repros **reference** the toolset — they don't copy it.
Think Bitcoin Core's `test/functional/test_framework/`, but for BDK.

## Quick start

```bash
# 1. Clone the toolset alongside your bdk repos
git clone https://github.com/bitcoindevkit/bdk-test-toolset.git

# 2. Edit config with your paths
vim bdk-test-toolset/config

# 3. Scaffold a new PR repro
./bdk-test-toolset/bdk-test new 500

# 4. Edit the test logic
cd bdk-pr500-repro
vim repro.sh

# 5. Run it
../bdk-test-toolset/bdk-test run
```

## Directory layout

```
~/your_wroking_dir/
├── bdk-test-toolset/          ← The toolset (this repo)
│   ├── bdk-test               ← CLI entry point
│   ├── lib.sh                 ← Core library (sourced by repros)
│   ├── config                 ← Global defaults
│   ├── scaffold/              ← Templates for `bdk-test new`
│   ├── rust/bdk-test-utils/   ← Rust crate (optional)
│   ├── examples/              ← Reference repros
│   └── tests/                 ← Toolset self-tests
│
├── bdk_wallet/                ← Your working repo (external)
├── bdk-cli/                   ← Your working repo (external)
│
└── bdk-pr500-repro/           ← Created by `bdk-test new 500`
    ├── repro.sh               ← Only PR-specific logic
    ├── README.md
    └── .gitignore
```

## Concepts

### 1. The library (`lib.sh`)

Every repro starts with:

```bash
source "../bdk-test-toolset/lib.sh"
```

This gives you:
- **Nigiri lifecycle:** `nigiri_up`, `nigiri_down`, `nigiri_rpc`, `nigiri_faucet`, `nigiri_mine`
- **bdk-cli management:** `bdk_cli_ensure`, `bdk_cli_build_source`, `bdk_cli_install_release`, `bdk_cli`
- **Wallet operations:** `bdk_wallet_init`, `bdk_wallet_fund`, `bdk_wallet_sync`
- **State:** `save_state`, `load_state`, `require_state`
- **Assertions:** `assert_eq`, `assert_gt`, `assert_contains`, `assert_mempool_has`, `assert_mempool_missing`
- **Utilities:** `log`, `warn`, `fail`, `step`, `done_test`, `require_command`, `btc_to_sats`, `sats_to_btc`, `cargo_path_dependency_prepare`

### 2. The CLI (`bdk-test`)

```bash
bdk-test new 500         # Scaffold a new PR repro
bdk-test new 500 --rust  # Scaffold with Rust crate template
bdk-test run             # Run repro.sh
bdk-test lint            # Validate script structure
bdk-test clean           # Stop nigiri
bdk-test clean --purge   # Stop nigiri + wipe data
bdk-test status          # Show current state
bdk-test version         # Toolset version
```

### 3. The Rust crate (`bdk-test-utils`)

For PRs that need to test wallet APIs directly (not via CLI):

```rust
// In your repro's Cargo.toml:
// bdk-test-utils = { path = "../../bdk-test-toolset/rust/bdk-test-utils" }

use bdk_test_utils::RegtestHarness;

let h = RegtestHarness::new()
    .with_descriptor(&desc, &change)
    .with_funding(Amount::ONE_BTC)
    .build()?;

// PR-specific test logic...
```

For Rust repros that switch between local checkouts with different package
versions, resolve the selected checkout before invoking Cargo:

```bash
cargo_path_dependency_prepare \
    "$PWD/rust-repro/Cargo.toml" \
    bdk_wallet \
    "$BDK_WALLET_REPO"

cargo test \
    --manifest-path "$PWD/rust-repro/Cargo.toml" \
    --config "$CARGO_PATH_DEPENDENCY_PATCH_CONFIG"
```

The helper reads the local package version, updates the consumer lockfile to
that exact version, and verifies with `cargo metadata` that Cargo resolved the
selected manifest. It exports the resolved name, path, manifest, version,
commit, and patch configuration as `CARGO_PATH_DEPENDENCY_*` variables.

## Dependencies

The toolset does NOT clone or manage `bdk_wallet` and `bdk-cli` for you. 
It references paths from its `config` file:

```bash
# bdk-test-toolset/config
BDK_WALLET_REPO=~/your_path/bdk_wallet
BDK_CLI_REPO=~/your_path/bdk-cli
```

Override per repro in your `repro.sh`:

```bash
BDK_WALLET_REPO=~/forks/bdk_wallet-experimental
```

## bdk-cli modes

| Mode | When to use | Config |
|---|---|---|
| `source` | Testing unreleased changes (most PRs) | `BDK_WALLET_REPO` + `BDK_CLI_REPO` |
| `release` | Demonstrating a bug on released code | `BDK_CLI_VERSION="2.1.0"` |
| `binary` | Pre-built binary | `BDK_BIN=/path/to/bdk-cli` |

Set via `BDK_CLI_MODE` env var or in `repro.sh`. Default: `source`.

## Writing a repro

A minimal repro looks like this:

```bash
#!/usr/bin/env bash
set -euo pipefail
source "${BDK_TOOLSET_DIR:-$(dirname "$0")/../bdk-test-toolset}/lib.sh"

WALLET_NAME="pr500"

run_test() {
    nigiri_up
    bdk_cli_ensure
    bdk_wallet_init
    bdk_wallet_fund 1

    # >>> Your PR-specific logic here <<<
    local addr=$(bdk_cli wallet --wallet "$WALLET_NAME" new_address | jq -r '.address')
    # ...

    done_test "PR #500: fix verified"
}
run_test
```

For complex PRs with multiple scenarios, use numbered multi-step scripts:

```bash
# 04-create-scenario.sh
source "$TOOLSET/lib.sh"
step "Setup v3 parent" && { ...; save_state V3_TXID "$txid"; }

# 05-verify-fix.sh
source "$TOOLSET/lib.sh"
require_state V3_TXID
step "Verify fix" && { ...; }
```

## Config reference

| Variable | Default | Description |
|---|---|---|
| `BDK_WALLET_REPO` | `~/your_path/bdk_wallet` | Path to bdk_wallet checkout |
| `BDK_CLI_REPO` | `~/your_path/bdk-cli` | Path to bdk-cli checkout |
| `NIGIRI_DIR` | `~/Library/Application Support/Nigiri` | Nigiri installation |
| `RPC_USER` / `RPC_PASS` | `admin1` / `123` | Bitcoin RPC credentials |
| `RPC_PORT` | `18443` | Regtest RPC port |
| `BDK_CLI_MODE` | `source` | Build mode |
| `BDK_TOOLSET_DIR` | Auto-detected | Override toolset location |
| `BDK_TEST_DEBUG` | `0` | Set to `1` for `set -x` |

## Running toolset self-tests

```bash
bash tests/test_lib.sh
```

## License

MIT
