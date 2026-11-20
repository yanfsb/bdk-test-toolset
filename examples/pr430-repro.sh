#!/usr/bin/env bash
# PR #430 reproduction — fee bump without RBF signaling
# Migrated from the original multi-script repro to single-file using the toolset.
#
# Original: cannot fee-bump a tx with nSequence = 0xFFFFFFFF
# PR fix: allow Wallet::build_fee_bump against non-RBF-signaling transactions
# when Core is running with fullrbf=true.
#
# Usage: ./repro.sh
#
# Prerequisites:
#   - bdk_wallet checked out on the PR branch (review/pr430-on-master)
#   - bdk-cli checked out on a review branch
#   - bitcoind (BDK_TEST_BACKEND=bitcoind) or Nigiri with Bitcoin Core 28+ (fullrbf: true)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
if [[ -n "${BDK_TOOLSET_DIR:-}" && -f "${BDK_TOOLSET_DIR}/lib.sh" ]]; then
    TOOLSET="$BDK_TOOLSET_DIR"
elif [[ -f "${SCRIPT_DIR}/../lib.sh" ]]; then
    TOOLSET="$(cd "${SCRIPT_DIR}/.." && pwd)"
elif [[ -f "${SCRIPT_DIR}/../bdk-test-toolset/lib.sh" ]]; then
    TOOLSET="$(cd "${SCRIPT_DIR}/../bdk-test-toolset" && pwd)"
elif [[ -f "${SCRIPT_DIR}/../../bdk-test-toolset/lib.sh" ]]; then
    TOOLSET="$(cd "${SCRIPT_DIR}/../../bdk-test-toolset" && pwd)"
else
    echo "Error: could not locate bdk-test-toolset/lib.sh. Set BDK_TOOLSET_DIR." >&2
    exit 1
fi
source "$TOOLSET/lib.sh"

WALLET_NAME="pr430"
BDK_CLI_MODE="source"
AMOUNT_SATS="${AMOUNT_SATS:-1000000}"
ORIGINAL_FEE_RATE="${ORIGINAL_FEE_RATE:-1}"
REPLACEMENT_FEE_RATE="${REPLACEMENT_FEE_RATE:-5}"

run_test() {
    step "Setup infrastructure"
    require_command jq
    nigiri_up

    # Assert full-RBF is enabled (required for this test)
    local fullrbf
    fullrbf="$(nigiri_rpc getmempoolinfo | jq -r '.fullrbf // false')"
    if [[ "$fullrbf" != "true" ]]; then
        fail "fullrbf must be true for this test (got: ${fullrbf})"
    fi
    log "fullrbf: ${fullrbf}"

    step "Build bdk-cli"
    # Apply clap patch to accept --enable_rbf false
    local patch_file="$PWD/patches/enable-rbf-false.patch"
    if [[ -f "$patch_file" ]]; then
        bdk_cli_build_source --patch "$patch_file"
    else
        bdk_cli_build_source
    fi

    step "Initialize wallet"
    bdk_wallet_init
    bdk_wallet_fund 1

    step "Create non-RBF transaction"
    local addr
    addr="$(bdk_cli wallet --wallet "$WALLET_NAME" new_address | jq -r '.address')"
    log "Target address: ${addr}"

    # Create a tx with --enable_rbf false → nSequence = 0xFFFFFFFF
    bdk_cli wallet --wallet "$WALLET_NAME" create_tx \
        --enable_rbf false \
        --fee_rate "$ORIGINAL_FEE_RATE" \
        --to "${addr}:${AMOUNT_SATS}" \
        | bdk_cli wallet --wallet "$WALLET_NAME" sign \
        | bdk_cli wallet --wallet "$WALLET_NAME" broadcast

    local orig_txid
    orig_txid="$(nigiri_rpc getrawmempool | jq -r '.[0]')"
    if [[ -z "$orig_txid" || "$orig_txid" == "null" ]]; then
        fail "Transaction not found in mempool"
    fi
    save_state "ORIG_TXID" "$orig_txid"
    log "Original txid: ${orig_txid}"

    # Verify nSequence == 0xFFFFFFFF (4294967295)
    local orig_raw
    orig_raw="$(nigiri_rpc getrawtransaction "$orig_txid" true)"
    local sequences
    sequences="$(echo "$orig_raw" | jq '[.vin[].sequence]')"
    log "Original sequences: ${sequences}"

    local max_seq
    max_seq="$(echo "$sequences" | jq 'max')"
    assert_gt "$max_seq" 4294967293 "nSequence should be > 0xFFFFFFFD (not signaling RBF)"

    # Get mempool entry for reference
    local orig_entry
    orig_entry="$(nigiri_rpc getmempoolentry "$orig_txid")"
    local orig_fee orig_vsize
    orig_fee="$(echo "$orig_entry" | jq -r '.fees.base')"
    orig_vsize="$(echo "$orig_entry" | jq -r '.vsize')"
    log "Original fee: ${orig_fee} sats, vsize: ${orig_vsize} vB"

    step "Bump fee"
    bdk_cli wallet --wallet "$WALLET_NAME" bump_fee \
        --txid "$orig_txid" \
        --fee_rate "$REPLACEMENT_FEE_RATE" \
        | bdk_cli wallet --wallet "$WALLET_NAME" sign \
        | bdk_cli wallet --wallet "$WALLET_NAME" broadcast

    # Get the new tx in mempool
    local mempool
    mempool="$(nigiri_rpc getrawmempool | jq -r '.[]')"

    # The replacement should be in the mempool
    local repl_txid=""
    for txid in $mempool; do
        if [[ "$txid" != "$orig_txid" ]]; then
            repl_txid="$txid"
            break
        fi
    done
    if [[ -z "$repl_txid" ]]; then
        fail "Replacement transaction not found in mempool"
    fi
    save_state "REPL_TXID" "$repl_txid"
    log "Replacement txid: ${repl_txid}"

    # Verify replacement has higher fee
    local repl_entry repl_fee
    repl_entry="$(nigiri_rpc getmempoolentry "$repl_txid")"
    repl_fee="$(echo "$repl_entry" | jq -r '.fees.base')"
    log "Replacement fee: ${repl_fee} sats"

    assert_gt "$repl_fee" "$orig_fee" "Replacement should have higher fee"

    # Verify original was evicted
    assert_mempool_missing "$orig_txid"
    assert_mempool_has "$repl_txid"

    # Verify they share a prevout (proof it's a real replacement)
    local orig_inputs repl_inputs
    orig_inputs="$(echo "$orig_raw" | jq '[.vin[].txid]')"
    local repl_raw
    repl_raw="$(nigiri_rpc getrawtransaction "$repl_txid" true)"
    repl_inputs="$(echo "$repl_raw" | jq '[.vin[].txid]')"

    local shared
    shared="false"
    # Check for shared prevout by comparing input txids
    for oi in $(echo "$orig_inputs" | jq -r '.[]'); do
        for ri in $(echo "$repl_inputs" | jq -r '.[]'); do
            if [[ "$oi" == "$ri" ]]; then
                shared="true"
                break 2
            fi
        done
    done
    if [[ "$shared" != "true" ]]; then
        fail "Replacement does not share a prevout with original — not a valid fee bump"
    fi
    log "Replacement shares at least one prevout with original ✓"

    done_test "PR #430: fee bump without RBF signaling works correctly

  Original:  ${orig_txid}
  Replacement: ${repl_txid}
  Original fee:  ${orig_fee} sats
  Replacement fee: ${repl_fee} sats
  Original evicted: yes
  Shares prevout: yes"
}

run_test "$@"
