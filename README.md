# bdk-test-toolset

Shell library, CLI, and Rust harness for writing and running reproducible tests against Bitcoin Dev Kit PRs (`bdk_wallet`, `bdk`, `bdk-tx`, `bdk-cli`).

Each PR repro references this repo instead of copying setup code, similar to Bitcoin Core's `test/functional/test_framework/`. It runs against a local `bitcoind` regtest node (no Docker required) or Nigiri, and exposes the same commands for interactive use, CI, and coding agents.

## Quick start

```bash
# Clone alongside your BDK checkouts
git clone https://github.com/yanfsb/bdk-test-toolset.git

# Check dependencies, backend availability, and detected repo paths
./bdk-test-toolset/bdk-test doctor

# Scaffold a PR repro (defaults to bdk_wallet)
./bdk-test-toolset/bdk-test new 500
cd repros/bdk-pr500-repro

# Edit repro.sh, then run and record a v2 run report
../../bdk-test-toolset/bdk-test run --report .bdk-test/run.json
```

To override detected repo paths or backend defaults per machine, copy `config.example` to `config.local` (gitignored).

## Layout

```text
work/
├── bdk-test-toolset/          # this repo
│   ├── bdk-test               # CLI entry point
│   ├── lib.sh                 # shared library sourced by repros
│   ├── config                 # default paths and backend detection
│   ├── config.example         # template for local overrides (config.local)
│   ├── scaffold/              # templates for `bdk-test new`
│   ├── rust/bdk-test-utils/   # optional Rust regtest harness
│   ├── examples/              # reference repros
│   ├── docs/                  # authoring and automation docs
│   ├── skills/                # agent review workflow
│   └── tests/                 # self-tests and CLI contract tests
├── bdk/
├── bdk_wallet/
├── bdk-tx/
├── bdk-cli/
└── repros/
    └── bdk-pr500-repro/       # created by `bdk-test new 500`
        ├── bdk-test.json      # non-secret repro metadata
        ├── repro.sh           # PR-specific test logic
        ├── notes/             # review tracing and draft comments
        └── .bdk-test/         # run reports and logs (gitignored)
```

## CLI

```bash
# Scaffold (targets: bdk_wallet, bdk, bdk-tx, bdk-cli)
bdk-test new 500
bdk-test new 500 --rust
bdk-test new 500 --target bdk --crate bdk_chain
bdk-test new 500 --target bdk-tx --rust
bdk-test new 500 --target bdk-cli

# Isolate a PR in a detached worktree without touching your main checkout
bdk-test checkout --repo bdk_wallet --pr 500 --worktree /tmp/wt-pr500

# Inspect, run, lint, and verify
bdk-test doctor [--format json]
bdk-test --repro-dir ../bdk-pr500-repro inspect [--format json]
bdk-test --repro-dir ../bdk-pr500-repro run --report ../bdk-pr500-repro/.bdk-test/run.json
bdk-test --repro-dir ../bdk-pr500-repro lint [--strict] [--format json]
bdk-test --repro-dir ../bdk-pr500-repro verify [--require-run-report] [--format json]

# Lifecycle
bdk-test status
bdk-test clean                 # stop regtest backend
bdk-test clean --purge         # stop backend and remove .data/ and state.env
bdk-test version
```

Relative `--report` and `--log` paths resolve against the caller's working directory, not inside `--repro-dir`.

## Writing a repro

Scaffolded scripts locate and source `lib.sh` via `BDK_TOOLSET_DIR`, `../bdk-test-toolset`, or `../../bdk-test-toolset`:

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

    local addr
    addr="$(bdk_cli wallet --wallet "$WALLET_NAME" new_address | jq -r '.address')"
    # PR-specific checks...

    done_test "PR #500 verified"
}
run_test "$@"
```

`lib.sh` provides regtest helpers (`nigiri_up`, `nigiri_down`, `nigiri_rpc`, `nigiri_faucet`, `nigiri_mine`), `bdk-cli` builders (`bdk_cli_ensure`, `bdk_cli_build_source`, `bdk_cli_install_release`), wallet helpers (`bdk_wallet_init`, `bdk_wallet_fund`, `bdk_wallet_sync`), state persistence (`save_state`, `load_state`, `require_state`), assertions (`assert_eq`, `assert_gt`, `assert_contains`, `assert_mempool_has`, `assert_mempool_missing`), and `cargo_path_dependency_prepare`.

For multi-step scenarios, split the repro into numbered scripts (`01-*.sh`, `02-*.sh`) and run them with `bdk-test run --step 02`.

## Regtest backends and bdk-cli modes

Select the regtest backend with `BDK_TEST_BACKEND`:

| Value | Behavior |
|---|---|
| `auto` (default) | Nigiri CLI/compose if available, else local `bitcoind` + `bitcoin-cli`, else raw `docker` |
| `bitcoind` | Local regtest `bitcoind` under `.data/` (no Docker needed) |
| `nigiri` | Nigiri CLI -> `docker compose` (`NIGIRI_DIR`) -> raw `docker` |

`NIGIRI_DIR` defaults to `~/Library/Application Support/Nigiri` on macOS and `~/.nigiri` on Linux.

Select how `bdk-cli` is obtained with `BDK_CLI_MODE`:

| Mode | Use case | Relevant config |
|---|---|---|
| `source` (default) | Testing unreleased PR changes | `BDK_WALLET_REPO`, `BDK_CLI_REPO` |
| `release` | Reproducing on a released version | `BDK_CLI_VERSION="4.0.0"` |
| `binary` | Pre-built binary | `BDK_BIN=/path/to/bdk-cli` |

## Rust repros (`bdk-test-utils`)

When a PR needs direct Rust API access instead of `bdk-cli`, use `--rust` with `bdk-test new` or depend on `rust/bdk-test-utils`:

```rust
use bdk_test_utils::RegtestHarness;

let h = RegtestHarness::new()
    .with_descriptor(&desc, &change)
    .with_funding(Amount::ONE_BTC)
    .build()?;
```

If a Rust repro switches between local checkouts with different versions, call `cargo_path_dependency_prepare` before running Cargo:

```bash
cargo_path_dependency_prepare "$PWD/rust-repro/Cargo.toml" bdk_wallet "$BDK_WALLET_REPO"
cargo test --manifest-path "$PWD/rust-repro/Cargo.toml" \
    --config "$CARGO_PATH_DEPENDENCY_PATCH_CONFIG"
```

## Config reference

Precedence: environment variable > `config.local` > `config`.

| Variable | Default | Purpose |
|---|---|---|
| `BDK_REPO`, `BDK_WALLET_REPO`, `BDK_TX_REPO`, `BDK_CLI_REPO` | Auto-detected (`../` or `../../`) | External BDK checkouts (never mutated) |
| `BDK_TEST_TARGET` | `bdk_wallet` | Default target for `bdk-test new` |
| `BDK_TEST_BACKEND` | `auto` | `auto`, `bitcoind`, or `nigiri` |
| `BDK_REPRO_DIR` | `$PWD` | Default repro directory |
| `BDK_TEST_FORMAT` | `text` | `text` or `json` |
| `BDK_TOOLSET_DIR` | Auto-detected | Override toolset location |
| `BDK_CLI_MODE` / `BDK_CLI_VERSION` | `source` / unset | `bdk-cli` source, release, or binary mode |
| `NIGIRI_DIR` | OS default | Nigiri data directory |
| `RPC_USER` / `RPC_PASS` / `RPC_PORT` | `admin1` / `123` / `18443` | Regtest RPC settings |
| `NO_COLOR` / `BDK_TEST_DEBUG` | unset / `0` | Plain output / shell trace (`set -x`) |

## Self-tests and docs

```bash
shellcheck -x lib.sh bdk-test
bash tests/test_lib.sh
bash tests/test_cli.sh
```

The self-tests run without Docker, Nigiri, or external BDK checkouts.

- [docs/authoring.md](docs/authoring.md): writing repros and target conventions
- [docs/automation.md](docs/automation.md): JSON schemas, exit codes, and agent/CI authorization boundaries
- [CONTRIBUTING.md](CONTRIBUTING.md): local checks and safety notes

## License

[MIT](LICENSE)
