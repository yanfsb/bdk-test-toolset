# AGENTS.md — bdk-test-toolset

## Architecture

- **Toolset is sourced, never copied.** Every PR repro does `source "../bdk-test-toolset/lib.sh"`. Think Bitcoin Core's `test_framework/` pattern.
- **Three layers:** `lib.sh` (shared library) → `bdk-test` (CLI entry point) → `scaffold/` (templates for `bdk-test new`).
- **The toolset owns no dependencies.** It references `bdk`, `bdk_wallet`, and `bdk-cli` at paths configured in `config` or env vars. It never clones, fetches, or manages branches.
- **The CLI is agent-neutral.** Humans, AI-assisted workflows, AI-handled phases, and CI use the same commands. Structured output is additive; human-readable text remains the default.
- **Nigiri auto-detects strategy at runtime:** `nigiri` CLI → `docker compose` with Nigiri dir → raw `docker`. Cached after first detection.

## Key commands

```bash
# Self-tests (no Docker needed)
bash tests/test_lib.sh

# Scaffold a new repro
./bdk-test new 500              # bash template
./bdk-test new 500 --rust       # bash + Rust crate template

# Run a repro
cd ../bdk-pr500-repro && ../bdk-test-toolset/bdk-test run

# Inspect a repro without starting services
../bdk-test-toolset/bdk-test --repro-dir "$PWD" inspect --format json

# Lint (bash -n on all .sh files + structural checks)
cd ../bdk-pr500-repro && ../bdk-test-toolset/bdk-test lint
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
2. `bdk-test-toolset/config` file
3. Fallback relative path (`../../bdk_wallet` relative to toolset dir)

This matters when testing with forks — set the env var or edit `repro.sh` at the top, don't modify the global config.

## State file conventions

- `bdk-test.json` is versioned, non-secret repro metadata.
- `.bdk-test/` contains runtime reports and logs and is gitignored.
- File: `$PWD/state.env` (overridable via `STATE_FILE` env var)
- Format: `export KEY='value'` (shell-sourceable)
- Keys are plain strings (no quoting in key name)
- Values are single-quoted by `save_state`
- The file is gitignored in the scaffold template

## Rust crate (`rust/bdk-test-utils/`)

- Skeleton/template — not production-ready
- Dependencies in Cargo.toml reference `bdk_wallet = "1.1"` and `bdk_bitcoind_rpc = "0.22"` — update these when the BDK ecosystem moves
- `RegtestHarness` uses a `Mutex<Wallet>` because BDK wallet operations borrow mutably — tests that access the wallet must lock
- The `sync_wallet` function uses the pre-2.0 `Emitter` API — will need updating when BDK migrates to the new chain source API

## Testing quirks

- Self-tests don't need Docker or Nigiri — they only test the pure library functions
- Self-tests use `export STATE_FILE="/tmp/..."` to avoid polluting real state
- `assert_eq` is string comparison; `assert_gt`, `wait_for`, `btc_to_sats`, and `sats_to_btc` use bash arithmetic / `awk` (no `bc` required)
- The `nigiri_rpc` wrapper strips ANSI color codes with `sed` because nigiri CLI emits them even when piped
- macOS `sed` requires `sed -i ''` (BSD sed) — the library handles this in `save_state`

## Roadmap

- Current: bash-based (this repo). Production use.
- Future: see `ROADMAP.md` for Rust-native design using `bitcoind` crate (no Docker dependency)
- The bash version is not deprecated until the Rust version is implemented and tested
