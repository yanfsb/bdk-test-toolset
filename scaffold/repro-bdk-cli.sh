#!/usr/bin/env bash
# bdk-pr-{{PR_NAME}}-repro
# Reproduction test for bdk-cli PR #{{PR_NAME}}
#
# This script sources the bdk-test-toolset library and validates bdk-cli
# behavior against a regtest backend (bitcoind or Nigiri).

set -euo pipefail

# Resolve toolset directory (explicit env var, sibling layout, or repros/ layout)
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
TOOLSET=""
for _candidate in \
    "${BDK_TOOLSET_DIR:-}" \
    "$SCRIPT_DIR/../bdk-test-toolset" \
    "$SCRIPT_DIR/../../bdk-test-toolset"; do
    if [[ -n "$_candidate" && -f "$_candidate/lib.sh" ]]; then
        TOOLSET="$(cd "$_candidate" && pwd)"
        break
    fi
done
if [[ -z "$TOOLSET" ]]; then
    echo "Error: could not locate bdk-test-toolset/lib.sh. Set BDK_TOOLSET_DIR." >&2
    exit 1
fi
# shellcheck source=/dev/null
source "$TOOLSET/lib.sh"

# ─────────────────────────────────────────────────────────
# PR-specific configuration
# ─────────────────────────────────────────────────────────

# Wallet name for this repro
WALLET_NAME="pr{{PR_NAME}}"

# Regtest backend: auto | bitcoind | nigiri
#   auto     — auto-detect available backend
#   bitcoind — run local regtest bitcoind (no Docker required)
#   nigiri   — use Nigiri / Docker
# BDK_TEST_BACKEND="${BDK_TEST_BACKEND:-bitcoind}"

# bdk-cli mode: source | release | binary
BDK_CLI_MODE="${BDK_CLI_MODE:-source}"

# Override these if testing with forks or worktrees:
# BDK_CLI_REPO="/path/to/bdk-cli"
# BDK_WALLET_REPO="/path/to/bdk_wallet"
# BDK_CLI_VERSION="4.0.0"    # for release mode

# ─────────────────────────────────────────────────────────
# Test logic
# ─────────────────────────────────────────────────────────

run_test() {
    # 1. Start infrastructure (supports bitcoind and nigiri via BDK_TEST_BACKEND)
    step "Setup infrastructure"
    require_command jq
    nigiri_up

    # 2. Ensure bdk-cli is available
    step "Build/install bdk-cli"
    bdk_cli_ensure
    # If you need a patch for bdk-cli, use:
    # bdk_cli_build_source --patch patches/my-patch.patch

    # 3. Initialize wallet
    step "Initialize wallet"
    bdk_wallet_init
    # Fund wallet if the CLI scenario needs spendable UTXOs:
    # bdk_wallet_fund 1

    # 4. PR-specific bdk-cli reproduction logic
    step "Reproduce bug / verify fix"
    # TODO: Replace with your bdk-cli PR-specific test
    #
    # Example:
    #   local out
    #   out="$(bdk_cli wallet --wallet "$WALLET_NAME" new_address)"
    #   assert_contains "$out" '"address"' "new_address should return a JSON address"

    # 5. Done
    done_test "PR #{{PR_NAME}}: bdk-cli test completed"
}

run_test "$@"
