#!/usr/bin/env bash
# bdk-pr-{{PR_NAME}}-repro
# Reproduction test for BDK PR #{{PR_NAME}}
#
# This script sources the bdk-test-toolset library and only contains
# the logic specific to this PR. All common operations (nigiri, wallet,
# bdk-cli build, assertions) come from lib.sh.

set -euo pipefail

# Resolve toolset directory
TOOLSET="${BDK_TOOLSET_DIR:-$(cd "$(dirname "$0")/../bdk-test-toolset" && pwd)}"
source "$TOOLSET/lib.sh"

# ─────────────────────────────────────────────────────────
# PR-specific configuration
# ─────────────────────────────────────────────────────────

# Wallet name for this repro
WALLET_NAME="pr{{PR_NAME}}"

# bdk-cli mode: source | release | binary
#   source  — build from local checkout with patch override
#   release — install from crates.io (to demonstrate bugs on released code)
#   binary  — use a pre-built binary (set BDK_BIN too)
BDK_CLI_MODE="${BDK_CLI_MODE:-source}"

# Override these if testing with forks or specific branches:
# BDK_WALLET_REPO="$HOME/www/btc/bdk-repos/bdk_wallet"
# BDK_CLI_REPO="$HOME/www/btc/bdk-repos/bdk-cli"
# BDK_CLI_VERSION="X.Y.Z"    # for release mode

# ─────────────────────────────────────────────────────────
# Test logic
# ─────────────────────────────────────────────────────────

run_test() {
    # 1. Start infrastructure
    step "Setup infrastructure"
    require_command jq curl docker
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
