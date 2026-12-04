# AGENTS.md — bdk-test-toolset

## Architecture

- **Toolset is sourced, never copied.** Every PR repro locates and sources `bdk-test-toolset/lib.sh` (checking `BDK_TOOLSET_DIR`, `../bdk-test-toolset`, and `../../bdk-test-toolset`). Think Bitcoin Core's `test_framework/` pattern.
- **Three layers:** `lib.sh` (shared library) → `bdk-test` (CLI entry point) → `scaffold/` (templates for `bdk-test new`).
- **The toolset never mutates user checkouts.** It references `bdk`, `bdk_wallet`, `bdk-tx`, and `bdk-cli` at paths configured in env vars, `config.local`, or `config`. An opt-in, non-destructive `bdk-test checkout --repo <repo> --pr <N> --worktree <path>` helper creates a detached worktree at an explicit path without touching existing branches or working trees.
- **The CLI is agent-neutral.** Humans, AI-assisted workflows, AI-handled phases, and CI use the same commands. Structured output is additive; human-readable text remains the default.
- **Pluggable regtest backends (`BDK_TEST_BACKEND=auto|bitcoind|nigiri`):** supports a Docker-free local `bitcoind` backend as well as Nigiri (`nigiri` CLI → `docker compose` with OS-aware `NIGIRI_DIR` → raw `docker`). Cached after first detection.

## Key commands

```bash
# Self-tests (no Docker needed)
bash tests/test_lib.sh
bash tests/test_cli.sh

# Check dependencies, backend availability, and configured repos
./bdk-test doctor
./bdk-test doctor --format json

# Scaffold a new repro (targets: bdk_wallet, bdk, bdk-tx, bdk-cli)
./bdk-test new 500                                # bash template (bdk_wallet)
./bdk-test new 500 --rust                         # bash + Rust crate template
./bdk-test new 500 --target bdk --crate chain     # workspace crate template
./bdk-test new 500 --target bdk-tx --rust         # bdk-tx template
./bdk-test new 500 --target bdk-cli               # bdk-cli template

# Opt-in non-destructive PR worktree
./bdk-test checkout --repo bdk_wallet --pr 500 --worktree /tmp/wt-pr500

# Run a repro (with machine-readable run report)
cd ../repros/bdk-pr500-repro && ../../bdk-test-toolset/bdk-test run --report .bdk-test/run.json

# Inspect a repro without starting services
../../bdk-test-toolset/bdk-test --repro-dir "$PWD" inspect --format json

# Lint (bash -n on all .sh files + structural checks)
cd ../repros/bdk-pr500-repro && ../../bdk-test-toolset/bdk-test lint --strict

# Verify review artifacts (manifest, lint --strict, notes, ai_slop, run.json)
../../bdk-test-toolset/bdk-test --repro-dir "$PWD" verify --require-run-report --format json
```

## Critical gotchas

### `fail()` calls `exit 1` — subshells required in tests

Any lib.sh function that hits `fail()` (`assert_eq` on mismatch, `require_state` on missing key, etc.) terminates the script. Self-tests use `expect_fail()` helper that wraps the call in a subshell:

```bash
expect_fail() {
    ( source "$TOOLSET_DIR/lib.sh" 2>/dev/null; "$@" )
    local rc=$?
    [[ $rc -ne 0 ]]
}
```

When writing tests that expect failure, always use a subshell or `expect_fail`. The main test script in `tests/test_lib.sh` is the reference.

### `save_state` quotes values for shell safety

`save_state` wraps values in single quotes before writing to `state.env`. Values with spaces work. Values with literal single quotes need escaping (`'` → `'\''`). See the quoting logic in `lib.sh:save_state()`.

### `require_state` echoes to stdout

Callers capture with `$(require_state KEY)`. The `load_state` function also works but doesn't fail on missing keys — use `require_state` when the key must exist.

### `bdk-test new` resolves relative to `$PWD`, not the toolset

Running `bdk-test new 500` from the BDK test scope creates `bdk-repos/bdk-tests/repros/bdk-pr500-repro/`. Running it from inside the toolset uses the same scope repro directory (the CLI resolves the toolset's parent and `repros/`). Existing repros with older names remain usable through `--repro-dir`.

## Config precedence (highest to lowest)

1. Environment variable (`export BDK_WALLET_REPO=...`)
2. `bdk-test-toolset/config.local` (gitignored machine-local overrides; copy from `config.example`)
3. `bdk-test-toolset/config` (portable defaults, including OS-aware `NIGIRI_DIR` and sibling/parent repo auto-detection)

This matters when testing with forks or worktrees — set the env var, use `config.local`, or override at the top of `repro.sh`; don't edit the tracked `config` file.

## State file conventions

- `bdk-test.json` is versioned, non-secret repro metadata.
- `.bdk-test/` contains runtime reports (`run.json`) and logs and is gitignored.
- File: `$PWD/state.env` (overridable via `STATE_FILE` env var)
- Format: `export KEY='value'` (shell-sourceable)
- Keys are plain strings (no quoting in key name)
- Values are single-quoted by `save_state`
- The file is gitignored in the scaffold template

## Rust crate (`rust/bdk-test-utils/`)

- Shared Rust test harness for integration repros
- Dependencies in `Cargo.toml` reference `bdk_wallet = { version = ">=3.0.0-rc.0, <4", features = ["rusqlite"] }` and `bdk_bitcoind_rpc = "0.22"` (with optional `electrum` and `esplora` chain-source features)
- `RegtestHarness` uses a `Mutex<Wallet>` because BDK wallet operations borrow mutably — tests that access the wallet must lock
- `sync_wallet` uses the current `bdk_bitcoind_rpc::Emitter` API (supporting both block emission and mempool updates)

## Testing quirks

- Self-tests don't need Docker or Nigiri — they only test the pure library and CLI contract functions
- Self-tests use `export STATE_FILE="/tmp/..."` to avoid polluting real state
- `assert_eq` is string comparison; `assert_gt`, `wait_for`, `btc_to_sats`, and `sats_to_btc` use bash arithmetic / `awk` (no `bc` required)
- The `nigiri_rpc` wrapper strips ANSI color codes with `sed` because nigiri CLI emits them even when piped
- `save_state` rewrites `state.env` via a pure-bash temp file + atomic `mv` (no `sed -i`), so values with `|`, `&`, `\`, or `'` work identically on macOS and Linux

## Roadmap

- Current: bash-based (this repo) with pluggable `bitcoind` and `nigiri` backends. Production use.
- Future: see `ROADMAP.md` for expanded Rust-native tooling
- The bash version is not deprecated until the Rust version is implemented and tested
