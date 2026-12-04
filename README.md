# bdk-test-toolset

Reusable testing toolkit for creating and running BDK PR reproduction tests.

**Pattern:** PR repros **reference** the toolset — they don't copy it.
Think Bitcoin Core's `test/functional/test_framework/`, but for BDK.

The toolset supports three equivalent collaboration modes:

- **Human writable:** a person edits `repro.sh` and runs the CLI directly.
- **AI assisted:** an agent proposes edits and commands; a person approves each phase.
- **AI handled:** an agent owns an authorized phase inside an explicit repro directory.

The core remains independent of any agent. Skills are distributed with the toolset,
and the CLI is also suitable for scripts and CI. Agents never gain permission to
publish GitHub reviews or purge runtime data automatically.

## Quick start

```bash
# 1. Clone the toolset alongside your bdk repos
git clone https://github.com/yanfsb/bdk-test-toolset.git

# 2. (Optional) Copy config.example to config.local for machine-specific paths
cp bdk-test-toolset/config.example bdk-test-toolset/config.local
vim bdk-test-toolset/config.local

# 3. Check local dependencies and regtest backend readiness
./bdk-test-toolset/bdk-test doctor

# 4. Scaffold a new PR repro
./bdk-test-toolset/bdk-test new 500

# 5. Edit the test logic
cd repros/bdk-pr500-repro
vim repro.sh

# 6. Run it (supports local bitcoind or Nigiri/Docker)
../../bdk-test-toolset/bdk-test run --report .bdk-test/run.json
```

## Directory layout

```
~/your_working_dir/
├── bdk-test-toolset/          ← The toolset (this repo)
│   ├── bdk-test               ← CLI entry point
│   ├── lib.sh                 ← Core library (sourced by repros)
│   ├── config                 ← Portable default config
│   ├── config.example         ← Example machine-local overrides
│   ├── config.local           ← Optional local overrides (gitignored)
│   ├── scaffold/              ← Templates for `bdk-test new`
│   ├── rust/bdk-test-utils/   ← Rust crate (optional)
│   ├── examples/              ← Reference repros
│   ├── docs/                  ← Authoring and automation contracts
│   ├── skills/                ← Agent Skills-compatible workflows
│   └── tests/                 ← Toolset self-tests and CLI contract tests
│
├── bdk/                       ← Your working repo (external)
├── bdk_wallet/                ← Your working repo (external)
├── bdk-tx/                    ← Your working repo (external)
├── bdk-cli/                   ← Your working repo (external)
│
└── repros/
    └── bdk-pr500-repro/       ← Created by `bdk-test new 500`
        ├── bdk-test.json      ← Versioned, non-secret repro metadata
        ├── repro.sh           ← Only PR-specific logic
        ├── notes/             ← Review tracing and draft comments
        ├── .bdk-test/         ← Runtime reports and logs (gitignored)
        └── .gitignore
```

## Concepts

### 1. The library (`lib.sh`)

Every scaffolded repro resolves `lib.sh` automatically across `BDK_TOOLSET_DIR`,
a sibling `../bdk-test-toolset/`, or `../../bdk-test-toolset/` (for `repros/` layouts),
and sources it:

```bash
source "$TOOLSET/lib.sh"
```

This gives you:
- **Regtest backend (`bitcoind` or `nigiri`):** `nigiri_up`, `nigiri_down`, `nigiri_rpc`, `nigiri_faucet`, `nigiri_mine` (controlled via `BDK_TEST_BACKEND=auto|bitcoind|nigiri`)
- **bdk-cli management:** `bdk_cli_ensure`, `bdk_cli_build_source`, `bdk_cli_install_release`, `bdk_cli`
- **Wallet operations:** `bdk_wallet_init`, `bdk_wallet_fund`, `bdk_wallet_sync`
- **State:** `save_state`, `load_state`, `require_state`
- **Assertions:** `assert_eq`, `assert_gt`, `assert_contains`, `assert_mempool_has`, `assert_mempool_missing`
- **Utilities:** `log`, `warn`, `fail`, `step`, `done_test`, `require_command`, `btc_to_sats`, `sats_to_btc`, `cargo_path_dependency_prepare`

### 2. The CLI (`bdk-test`)

```bash
bdk-test new 500                                    # Scaffold bdk-pr500-repro (default: bdk_wallet)
bdk-test new 500 --rust                             # Scaffold with Rust crate template
bdk-test new 500 --target bdk --crate bdk_chain     # Scaffold a bdk PR repro targeting a specific crate
bdk-test new 500 --target bdk-tx --rust             # Scaffold a bdk-tx PR repro
bdk-test new 500 --target bdk-cli                   # Scaffold a bdk-cli PR repro
bdk-test doctor                                     # Check dependencies, backend availability, and repos
bdk-test doctor --format json                       # Structured environment diagnostics
bdk-test inspect --format json                      # Inspect metadata for agents/CI
bdk-test checkout --repo bdk_wallet --pr 500 --worktree /tmp/wt-pr500
                                                    # Opt-in detached worktree for a PR (non-destructive)
bdk-test --repro-dir ../bdk-pr500-repro run --report ../bdk-pr500-repro/.bdk-test/run.json
bdk-test lint [--strict]                            # Validate script structure
bdk-test lint --strict --format json                # Structured strict lint result
bdk-test verify [--require-run-report]              # Deterministic review gate (manifest, lint, notes, ai_slop, run.json)
bdk-test verify --require-run-report --format json  # Structured verify result
bdk-test clean                                      # Stop regtest backend (bitcoind or nigiri)
bdk-test clean --purge                              # Stop backend + wipe data and state.env
bdk-test status                                     # Show current state
bdk-test version                                    # Toolset version
```

Supported `--target` values are `bdk_wallet`, `bdk`, `bdk-tx`, and `bdk-cli`.
Use `--crate <name>` with Rust/workspace targets (such as `--target bdk`) to
wire the generated `rust-repro/Cargo.toml` to a specific crate.

### 3. Regtest backends (`BDK_TEST_BACKEND`)

`lib.sh` supports running regtest via either a local `bitcoind` process (no
Docker required) or Nigiri/Docker:

| `BDK_TEST_BACKEND` | Behavior |
|---|---|
| `auto` (default) | Prefer Nigiri CLI/compose if installed, else local `bitcoind` + `bitcoin-cli`, else raw `docker` |
| `bitcoind` | Run a local regtest `bitcoind` managed under `.data/` (no Docker needed) |
| `nigiri` | Use Nigiri CLI → `docker compose` (`NIGIRI_DIR`) → raw `docker` |

`NIGIRI_DIR` defaults per OS:
- **macOS:** `~/Library/Application Support/Nigiri`
- **Linux:** `~/.nigiri`

Override `NIGIRI_DIR` in your environment or `config.local` if Nigiri is
installed elsewhere.

### 4. The Rust crate (`bdk-test-utils`)

For PRs that need to test wallet APIs directly (not via CLI):

```rust
// In your repro's Cargo.toml:
// bdk-test-utils = { path = "../../../bdk-test-toolset/rust/bdk-test-utils" }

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

## Dependencies and config

The toolset does NOT mutate your `bdk`, `bdk_wallet`, `bdk-tx`, or `bdk-cli`
checkouts. By default it auto-detects sibling/parent checkouts via `config`.
For machine-local overrides, copy `config.example` to `config.local` (gitignored):

```bash
# bdk-test-toolset/config.local (gitignored)
BDK_REPO=~/your_path/bdk
BDK_WALLET_REPO=~/your_path/bdk_wallet
BDK_TX_REPO=~/your_path/bdk-tx
BDK_CLI_REPO=~/your_path/bdk-cli
```

Override per repro in your `repro.sh` or environment:

```bash
BDK_WALLET_REPO=~/forks/bdk_wallet-experimental
```

When you want to isolate a PR checkout without touching your working branch,
you can opt in to the non-destructive worktree helper:

```bash
bdk-test checkout --repo bdk_wallet --pr 500 --worktree /tmp/bdk-wallet-pr500
```

This fetches the PR ref into a new detached git worktree at the requested path
and never modifies your existing checkout.

## bdk-cli modes

| Mode | When to use | Config |
|---|---|---|
| `source` | Testing unreleased changes (most PRs) | `BDK_WALLET_REPO` + `BDK_CLI_REPO` |
| `release` | Demonstrating a bug on released code | `BDK_CLI_VERSION="4.0.0"` |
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
| `BDK_REPO` | Auto-detected (`../bdk` or `../../bdk`) | Path to `bdk` checkout |
| `BDK_WALLET_REPO` | Auto-detected (`../bdk_wallet` or `../../bdk_wallet`) | Path to `bdk_wallet` checkout |
| `BDK_TX_REPO` | Auto-detected (`../bdk-tx` or `../../bdk-tx`) | Path to `bdk-tx` checkout |
| `BDK_CLI_REPO` | Auto-detected (`../bdk-cli` or `../../bdk-cli`) | Path to `bdk-cli` checkout |
| `BDK_TEST_TARGET` | `bdk_wallet` | Default target for new repros (`bdk_wallet`, `bdk`, `bdk-tx`, `bdk-cli`) |
| `BDK_TEST_BACKEND` | `auto` | Regtest backend (`auto`, `bitcoind`, or `nigiri`) |
| `BDK_REPRO_DIR` | current directory | Default repro directory for CLI commands |
| `BDK_TEST_FORMAT` | `text` | Default output format (`text` or `json`) |
| `NO_COLOR` | unset | Set to `1` to suppress ANSI output |
| `NIGIRI_DIR` | macOS: `~/Library/Application Support/Nigiri`<br>Linux: `~/.nigiri` | Nigiri installation directory (override via env or `config.local`) |
| `RPC_USER` / `RPC_PASS` | `admin1` / `123` | Bitcoin RPC credentials |
| `RPC_PORT` | `18443` | Regtest RPC port |
| `BDK_CLI_MODE` | `source` | Build mode (`source`, `release`, or `binary`) |
| `BDK_CLI_VERSION` | unset (e.g. `4.0.0`) | Version for `release` mode |
| `BDK_TOOLSET_DIR` | Auto-detected | Override toolset location |
| `BDK_TEST_DEBUG` | `0` | Set to `1` for `set -x` |

## Running toolset self-tests

```bash
bash tests/test_lib.sh
bash tests/test_cli.sh
```

The CLI contract tests do not require Docker, Nigiri, or a BDK checkout. They
cover the versioned manifest, explicit repro paths, structured inspection,
`doctor`, lint output, run reports, exit codes, and `NO_COLOR` behavior.

See [`docs/authoring.md`](docs/authoring.md) for writing repros and
[`docs/automation.md`](docs/automation.md) for the human/CI/agent contract.

## License

MIT
