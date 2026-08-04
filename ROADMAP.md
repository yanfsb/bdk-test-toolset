# bdk-test-toolset — Rust-native design

Future architecture for when we're ready to move from bash to Rust.

## Why Rust

| Aspect | Bash (current) | Rust (future) |
|---|---|---|
| Type safety | None | `Txid`, `Amount`, `Result<T,E>` |
| Refactoring | Runtime crash | Compile error |
| Test runner | Script solto | `cargo test` (discovery, parallel, filter, report) |
| Assertions | `assert_eq` manual | `assert_eq!`, `assert_matches!`, `pretty_assertions` |
| Debugging | `set -x` + echo | `RUST_LOG=trace`, backtrace, debugger |
| Dependencies | `command -v` manual | Cargo resolve tudo |
| Editor support | Syntax highlight only | rust-analyzer, completions, inline errors |
| CI integration | Script frágil | `cargo test` nativo |
| Parallelism | None | `cargo test -- --test-threads=4` |
| Compile time | Zero | ~5-10s incremental |
| Shell piping | Natural | `std::process::Command` verbose |

## Philosophy

- **Rust as core**, bash as escape hatch for CLI-specific smoke tests
- Replace bash's `lib.sh` with a proper Rust library crate
- Replace `bdk-test` CLI bash script with a Rust binary
- Use `bitcoind` crate instead of Nigiri/Docker (spawns bitcoind directly per test)
- Each repro is a mini Rust project, not a shell script
- `cargo test` is the test runner — free parallel execution, filtering, reporting

## Directory structure

```
bdk-test-toolset/
├── Cargo.toml                       # Workspace
│
├── bdk-test/                        # CLI binary (replaces bash bdk-test)
│   └── src/
│       ├── main.rs                  # Dispatch: new, run, lint, clean, status
│       ├── scaffold.rs              # `bdk-test new pr500` → generates Rust project
│       ├── lint.rs                  # Shellcheck-like lints + cargo check
│       └── config.rs                # Read toolset config, env overrides
│
├── bdk-test-utils/                  # Library crate (replaces lib.sh)
│   └── src/
│       ├── lib.rs                   # Re-exports, prelude module
│       ├── harness.rs               # BdkTestHarness — the "run_test()" equivalent
│       ├── bitcoind.rs              # Wrap bitcoind crate with Nigiri-compatible config
│       ├── wallet.rs                # Wallet lifecycle (create, sync, fund)
│       ├── cli.rs                   # bdk-cli subprocess runner (for CLI-specific tests)
│       └── assertions.rs            # assert_mempool, assert_balance, assert_tx_version
│
├── scaffold/                        # Templates for `bdk-test new`
│   └── repro/                       # Generated Rust project template
│       ├── Cargo.toml               # Depends on bdk-test-utils + bdk_wallet
│       └── tests/
│           └── repro.rs             # Test entry point with `#[test]` functions
│
└── examples/                        # Reference repros (Rust, not bash)
```

## Key crates (external dependencies)

| Crate | What it provides |
|---|---|
| `bitcoind` | Spawn a real `bitcoind` process per `#[test]`. Auto-download binary, temp datadir, drop = cleanup. No Docker needed. |
| `electrsd` | Same pattern for electrs (if needed for Electrum-based tests) |
| `bdk_wallet` | The wallet library under test — path dep to local checkout |
| `bdk_bitcoind_rpc` | RPC emitter for syncing wallet against bitcoind |
| `clap` | CLI argument parsing for `bdk-test` binary |
| `serde` / `serde_json` | Config parsing, state persistence |

## The core: `BdkTestHarness`

This is the Rust equivalent of `lib.sh`'s `nigiri_up` + `bdk_cli_ensure` + `bdk_wallet_init` + `bdk_wallet_fund`.

```rust
// bdk-test-utils/src/harness.rs

use anyhow::Result;
use bitcoind::BitcoinD;
use bdk_wallet::bitcoin::Amount;
use bdk_wallet::Wallet;

pub struct BdkTestHarness {
    pub bitcoind: BitcoinD,          // Running bitcoind process
    pub wallet: Wallet,              // In-memory or persisted wallet
    pub cli: CliRunner,              // Optional: bdk-cli subprocess runner
    datadir: TempDir,                // Cleaned up on drop
}

pub struct BdkTestHarnessBuilder {
    bdk_wallet_path: Option<PathBuf>,  // For [patch.crates-io] override
    bdk_cli_path: Option<PathBuf>,     // For bdk-cli subprocess runner
    bdk_cli_mode: CliMode,             // Build from source, install release, or pre-built
    wallet_name: String,
    funding_amount: Option<Amount>,
    descriptor: Option<String>,
    change_descriptor: Option<String>,
    full_rbf: bool,                    // Set fullrbf=1 in bitcoin.conf
}

impl BdkTestHarnessBuilder {
    pub fn new() -> Self { /* defaults */ }

    /// Path to local bdk_wallet checkout (for [patch.crates-io] override).
    pub fn with_bdk_wallet_at(mut self, path: impl Into<PathBuf>) -> Self;

    /// Path to local bdk-cli checkout (for CLI subprocess tests).
    pub fn with_bdk_cli_at(mut self, path: impl Into<PathBuf>) -> Self;

    /// bdk-cli build mode: source, release, or pre-built.
    pub fn with_bdk_cli_mode(mut self, mode: CliMode) -> Self;

    /// Use custom descriptors instead of auto-generating.
    pub fn with_descriptors(mut self, external: &str, internal: &str) -> Self;

    /// Fund the wallet with this amount after creation.
    pub fn with_funding(mut self, amount: Amount) -> Self;

    /// Wallet name for bdk-cli operations.
    pub fn with_wallet_name(mut self, name: &str) -> Self;

    /// Enable full-RBF on the bitcoind node.
    pub fn with_full_rbf(mut self) -> Self;

    /// Build and return a ready-to-use harness.
    pub fn build(self) -> Result<BdkTestHarness>;
}

impl BdkTestHarness {
    /// Quick one-liner for simple tests.
    pub fn regtest() -> BdkTestHarnessBuilder { BdkTestHarnessBuilder::new() }

    /// Sync the wallet against the bitcoind backend.
    pub fn sync(&self) -> Result<()>;

    /// Mine N blocks.
    pub fn mine_blocks(&self, n: u64) -> Result<()>;

    /// Get mempool entry for a txid.
    pub fn mempool_entry(&self, txid: &Txid) -> Option<MempoolEntry>;

    /// Send funds to an address.
    pub fn send_to_address(&self, addr: &Address, amount: Amount) -> Result<Txid>;

    /// Access the configured bdk-cli as a subprocess runner.
    pub fn cli(&self) -> &CliRunner;
}

// Drop impl: stops bitcoind, cleans up temp dir
impl Drop for BdkTestHarness {
    fn drop(&mut self) { /* bitcoind process killed automatically */ }
}
```

## The `CliRunner` — for tests that need the actual bdk-cli binary

Some PRs (like PR430 with `--enable_rbf false`) need to test behavior **through the CLI interface**, not just the library API. For those:

```rust
// bdk-test-utils/src/cli.rs

pub enum CliMode {
    /// Build from source with [patch.crates-io] override
    Source { wallet_repo: PathBuf, cli_repo: PathBuf },
    /// Install from crates.io
    Release { version: String },
    /// Use pre-built binary
    Binary { path: PathBuf },
}

pub struct CliRunner {
    binary: PathBuf,
    datadir: PathBuf,
    wallet_name: String,
}

impl CliRunner {
    /// Run a bdk-cli command and return the parsed JSON result.
    /// Example: cli.run(["wallet", "-w", "pr500", "new_address"])
    pub fn run(&self, args: &[&str]) -> Result<serde_json::Value>;

    /// Run a bdk-cli command expecting raw text output.
    pub fn run_text(&self, args: &[&str]) -> Result<String>;

    /// Pipe operations: create_tx → sign → broadcast
    pub fn create_sign_broadcast(&self, args: &[&str]) -> Result<Txid>;

    /// Bump fee on a transaction.
    pub fn bump_fee(&self, txid: &Txid, fee_rate: u64) -> Result<Txid>;
}
```

## Bitcoind integration (replace Nigiri)

```rust
// bdk-test-utils/src/bitcoind.rs

use bitcoind::BitcoinD;
use bitcoind::Conf;

/// Create a regtest bitcoind with Nigiri-compatible config.
pub fn spawn_regtest_bitcoind(datadir: &Path) -> Result<BitcoinD> {
    let conf = Conf {
        rpc_user: "admin1".to_string(),
        rpc_pass: "123".to_string(),
        // Full RBF support
        extra_args: vec!["-fullrbf=1".to_string()],
        ..Conf::default()
    };

    let bitcoind = BitcoinD::with_conf(datadir, conf)?;
    
    // Mine initial blocks so the wallet has spendable coins
    bitcoind.client.generate_to_address(101, &faucet_address())?;
    
    Ok(bitcoind)
}
```

No more Docker. No more Nigiri. `bitcoind` downloads the Bitcoin Core binary on first use and caches it. Each test gets a fresh regtest node that dies when the test ends.

## A repro in Rust

### What `bdk-test new pr500 --rust` generates:

```
bdk-pr500-repro/
├── Cargo.toml
├── README.md
└── tests/
    └── repro.rs
```

### `Cargo.toml`

```toml
[package]
name = "bdk-pr500-repro"
version = "0.0.1"
edition = "2021"

[dev-dependencies]
bdk_test_utils = { path = "../bdk-test-toolset/bdk-test-utils" }
bdk_wallet = { path = "../bdk_wallet" }
anyhow = "1"
```

### `tests/repro.rs`

```rust
use bdk_test_utils::prelude::*;
use bdk_wallet::bitcoin::Amount;

/// PR #500: TRUC coin selection should not include v3 UTXOs in v2 txs.
#[test]
fn v2_tx_rejects_unconfirmed_v3_utxo() -> Result<()> {
    let h = BdkTestHarness::regtest()
        .with_bdk_wallet_at("../bdk_wallet")
        .with_wallet_name("pr500")
        .with_funding(Amount::ONE_BTC)
        .build()?;

    // Create a v3 (TRUC) transaction and keep it unconfirmed
    let v3_txid = h.cli().run(&[
        "wallet", "-w", "pr500",
        "create_tx",
        "--version", "3",
        "--to", &format!("{}:50000000", h.new_address()?),
    ])?;
    h.cli().create_sign_broadcast(&[...])?;
    
    // Sync wallet — now has untrusted_pending from the v3 tx
    h.sync()?;
    assert!(h.wallet.balance().untrusted_pending > Amount::ZERO);

    // Try to create a v2 tx spending enough to need the unconfirmed UTXO
    let result = h.cli().run(&[
        "wallet", "-w", "pr500",
        "create_tx",
        "--to", &format!("{}:{}", h.new_address()?, Amount::ONE_BTC.to_sat() + 10_000_000),
    ]);

    // With the fix: coin selection fails because v3 UTXO is filtered out
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("InsufficientFunds"));

    Ok(())
}
```

### Running it

```bash
cd bdk-pr500-repro
cargo test                          # All tests
cargo test -- --nocapture           # Show output
cargo test v2_tx                    # Filter by name
cargo test -- --test-threads=1      # Sequential (mempool-sensitive tests)
```

## CLI design (Rust binary)

```bash
bdk-test new pr500                  # Scaffold Rust project
bdk-test new pr500 --bash           # Scaffold bash version (legacy escape hatch)
bdk-test run                        # cargo test in current directory
bdk-test run --nocapture            # cargo test -- --nocapture
bdk-test run --test repro           # Run specific test file
bdk-test lint                       # cargo check + clippy
bdk-test clean                      # Kill stale bitcoind processes + wipe data
bdk-test status                     # Check toolset version, config, cached binaries
```

## State management

Instead of `state.env` (bash key=value file), use a typed config struct:

```rust
// bdk-test-utils/src/state.rs

#[derive(Serialize, Deserialize)]
pub struct ReproState {
    pub xprv: String,
    pub descriptor: String,
    pub change_descriptor: String,
    pub wallet_name: String,
    pub txids: HashMap<String, Txid>,       // Named txids for later steps
    pub custom: HashMap<String, String>,     // Arbitrary key-value for PR-specific state
}

impl ReproState {
    pub fn load(path: &Path) -> Result<Self>;
    pub fn save(&self, path: &Path) -> Result<()>;
    pub fn set(&mut self, key: &str, value: &str);
    pub fn get(&self, key: &str) -> Option<&str>;
}
```

## Migration path from bash

1. **Phase 1 (now):** Bash toolset as built. Production use.
2. **Phase 2:** Implement `bdk-test-utils` Rust crate alongside bash. New PRs can choose Rust.
3. **Phase 3:** Port `bdk-test` CLI to Rust, keeping bash compat.
4. **Phase 4:** Replace `nigiri`/Docker with `bitcoind` crate. Faster, no Docker dependency.
5. **Phase 5:** Deprecate bash scaffold. `bdk-test new` generates Rust by default.

## Open questions

- **Faucet:** The `bitcoind` crate mines 101 blocks on startup for coinbase maturity. The faucet pattern (`nigiri_faucet`) becomes unnecessary — the harness funds the wallet directly via `sendtoaddress` + mine.
- **Chopsticks:** Current toolset uses Chopsticks for Liquid/Elements testing. For Elements, we'd need `elementsd` crate (same pattern as `bitcoind`).
- **Electrs:** If Electrum-based sync is needed, `electrsd` provides the same spawn-on-test pattern.
- **bdk-cli source build:** The `patch.crates-io` override in Cargo is a runtime config for `cargo build`. In Rust, we'd do this via a build script that generates `.cargo/config.toml`, or by having the repro's `Cargo.toml` use a `[patch]` section that points to the local checkout — but this doesn't affect the bdk-cli binary, only the repro's own dependencies. For testing bdk-cli itself, we'd still need to shell out to `cargo build`.

## Decision log

- **2025-08:** Started with bash for speed. Proven pattern from existing repros.
- **Future:** Rust-native version using `bitcoind` crate, no Docker dependency. Bash retained as escape hatch for quick smoke tests.
