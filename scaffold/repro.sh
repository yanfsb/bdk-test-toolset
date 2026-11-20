#!/usr/bin/env bash
# bdk-pr-{{PR_NAME}}-repro
# Reproduction test for BDK PR #{{PR_NAME}}
#
# This script sources the bdk-test-toolset library and only contains
# the logic specific to this PR. All common operations (regtest backend,
# wallet, bdk-cli build, assertions) come from lib.sh.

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
#   source  — build from local checkout with patch override
#   release — install from crates.io (to demonstrate bugs on released code)
#   binary  — use a pre-built binary (set BDK_BIN too)
BDK_CLI_MODE="${BDK_CLI_MODE:-source}"

# Override these if testing with forks or specific branches:
# BDK_WALLET_REPO="/path/to/bdk_wallet"
# BDK_CLI_REPO="/path/to/bdk-cli"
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

    # 3. Initialize and fund wallet
    step "Initialize wallet"
    bdk_wallet_init
    bdk_wallet_fund 1

    # 4. PR-specific reproduction logic
    step "Reproduce bug / verify fix"
    # TODO: Replace with your PR-specific test
    #
    # Example patterns:
    #
    # Create a transaction:
    #   local addr=$(bdk_cli wallet --wallet "$WALLET_NAME" new_address | jq -r '.address')
    #   bdk_cli wallet --wallet "$WALLET_NAME" create_tx --to "$addr:1000000" --fee_rate 1 \
    #       | bdk_cli wallet --wallet "$WALLET_NAME" sign \
    #       | bdk_cli wallet --wallet "$WALLET_NAME" broadcast
    #
    # Query mempool:
    #   local txid=$(nigiri_rpc getrawmempool | jq -r '.[0]')
    #   assert_mempool_has "$txid"
    #
    # Check wallet balance:
    #   bdk_wallet_sync
    #   local balance=$(bdk_cli wallet --wallet "$WALLET_NAME" balance | jq -r '.untrusted_pending')
    #   assert_gt "$balance" 0 "Should have pending balance"
    #
    # Bump fee:
    #   bdk_cli wallet --wallet "$WALLET_NAME" bump_fee --txid "$txid" --fee_rate 5 \
    #       | bdk_cli wallet --wallet "$WALLET_NAME" sign \
    #       | bdk_cli wallet --wallet "$WALLET_NAME" broadcast

    # 5. Done
    done_test "PR #{{PR_NAME}}: test completed"
}

run_test "$@"
