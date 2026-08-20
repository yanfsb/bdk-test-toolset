#!/usr/bin/env bash
# bdk-test-toolset — self-tests
# Test that lib.sh functions work correctly without requiring Docker/nigiri.
#
# Usage: bash tests/test_lib.sh

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
TOOLSET_DIR="$(dirname "$SCRIPT_DIR")"

export BDK_TOOLSET_DIR="$TOOLSET_DIR"
export STATE_FILE="/tmp/bdk-test-toolset-test-state.env"

PASS=0
FAIL=0

reset_state() { rm -f "$STATE_FILE"; }
green()  { printf "\033[0;32mPASS\033[0m %s\n" "$*"; PASS=$((PASS + 1)); }
red()    { printf "\033[0;31mFAIL\033[0m %s\n" "$*" >&2; FAIL=$((FAIL + 1)); }

# Helper: run a command that is expected to fail (calls exit internally).
# Returns 0 if the command exited non-zero (expected), 1 if it succeeded (unexpected).
expect_fail() {
    ( source "$TOOLSET_DIR/lib.sh" 2>/dev/null; "$@" )
    local rc=$?
    [[ $rc -ne 0 ]]
}

# Helper: run a command that is expected to succeed.
# Returns 0 if the command succeeded, 1 if it failed.
expect_pass() {
    ( source "$TOOLSET_DIR/lib.sh" 2>/dev/null; "$@" )
    local rc=$?
    [[ $rc -eq 0 ]]
}

test_save_and_load_state() {
    reset_state
    source "$TOOLSET_DIR/lib.sh"

    save_state "TEST_KEY" "hello world"
    local val
    val="$(load_state "TEST_KEY")"
    if [[ "$val" == "hello world" ]]; then
        green "save_state + load_state works"
    else
        red "save_state + load_state: expected 'hello world', got '$val'"
    fi
}

test_require_state_missing() {
    reset_state

    if expect_fail require_state "NONEXISTENT_KEY" "custom error"; then
        green "require_state fails for missing key"
    else
        red "require_state should have failed for missing key"
    fi
}

test_require_state_present() {
    reset_state
    # Source in a subshell to set state first, then call require_state
    (
        source "$TOOLSET_DIR/lib.sh"
        save_state "PRESENT_KEY" "exists"
        require_state "PRESENT_KEY"
    ) 2>/dev/null
    if [[ $? -eq 0 ]]; then
        green "require_state returns value for existing key"
    else
        red "require_state failed for existing key"
    fi
}

test_assert_eq() {
    if expect_pass assert_eq "foo" "foo" "should match"; then
        green "assert_eq passes when equal"
    else
        red "assert_eq failed on matching values"
    fi

    if expect_fail assert_eq "foo" "bar" "should differ"; then
        green "assert_eq fails when not equal"
    else
        red "assert_eq should have failed for different values"
    fi
}

test_assert_contains() {
    if expect_pass assert_contains "hello world" "world"; then
        green "assert_contains passes when substring found"
    else
        red "assert_contains failed on matching substring"
    fi

    if expect_fail assert_contains "hello" "xyz"; then
        green "assert_contains fails when substring missing"
    else
        red "assert_contains should have failed for missing substring"
    fi
}

test_assert_gt() {
    if expect_pass assert_gt "100" "50"; then
        green "assert_gt passes when actual > threshold"
    else
        red "assert_gt failed on valid comparison"
    fi

    if expect_fail assert_gt "10" "100"; then
        green "assert_gt fails when actual <= threshold"
    else
        red "assert_gt should have failed when actual <= threshold"
    fi
}

test_btc_to_sats() {
    source "$TOOLSET_DIR/lib.sh"

    local sats
    sats="$(btc_to_sats 1.5)"
    if [[ "$sats" == "150000000" ]]; then
        green "btc_to_sats 1.5 -> 150000000"
    else
        red "btc_to_sats 1.5 -> $sats (expected 150000000)"
    fi
}

test_sats_to_btc() {
    source "$TOOLSET_DIR/lib.sh"

    local btc
    btc="$(sats_to_btc 150000000)"
    if [[ "$btc" == "1.50000000" ]]; then
        green "sats_to_btc 150000000 -> 1.50000000"
    else
        red "sats_to_btc 150000000 -> $btc (expected 1.50000000)"
    fi
}

test_require_command() {
    if expect_pass require_command bash; then
        green "require_command passes for 'bash'"
    else
        red "require_command failed for 'bash' (should exist)"
    fi

    if expect_fail require_command nonexistent_command_xyz; then
        green "require_command fails for nonexistent command"
    else
        red "require_command should have failed for nonexistent command"
    fi
}

test_state_overwrite() {
    reset_state
    source "$TOOLSET_DIR/lib.sh"

    save_state "OVERWRITE_KEY" "first"
    save_state "OVERWRITE_KEY" "second"
    local val
    val="$(load_state "OVERWRITE_KEY")"
    if [[ "$val" == "second" ]]; then
        green "state overwrite: second write wins"
    else
        red "state overwrite: expected 'second', got '$val'"
    fi
}

test_config_loads() {
    if [[ -f "$TOOLSET_DIR/config" ]]; then
        green "config file exists"
    else
        red "config file missing at $TOOLSET_DIR/config"
    fi

    # Source config and check defaults
    source "$TOOLSET_DIR/config"

    if [[ -n "${BDK_REPO:-}" ]]; then
        green "BDK_REPO is set: ${BDK_REPO}"
    else
        red "BDK_REPO is not set"
    fi

    if [[ -n "${BDK_WALLET_REPO:-}" ]]; then
        green "BDK_WALLET_REPO is set: ${BDK_WALLET_REPO}"
    else
        red "BDK_WALLET_REPO is not set"
    fi

    if [[ -n "${RPC_USER:-}" ]]; then
        green "RPC_USER default is set"
    else
        red "RPC_USER default is not set"
    fi
}

test_cargo_path_dependency_helper_available() {
    source "$TOOLSET_DIR/lib.sh"

    if declare -F cargo_path_dependency_prepare >/dev/null; then
        green "cargo_path_dependency_prepare is available"
    else
        red "cargo_path_dependency_prepare is missing"
    fi
}

test_cargo_path_dependency_rejects_missing_manifest() {
    if expect_fail cargo_path_dependency_prepare \
        "/tmp/bdk-test-missing-consumer/Cargo.toml" \
        "bdk_wallet" \
        "/tmp/bdk-test-missing-checkout"; then
        green "cargo_path_dependency_prepare rejects missing manifests"
    else
        red "cargo_path_dependency_prepare should reject missing manifests"
    fi
}

# ─────────────────────────────────────────────────────────
# Run all tests
# ─────────────────────────────────────────────────────────

echo "════════════════════════════════════════"
echo "  bdk-test-toolset self-tests"
echo "════════════════════════════════════════"
echo ""

test_save_and_load_state
test_require_state_missing
test_require_state_present
test_assert_eq
test_assert_contains
test_assert_gt
test_btc_to_sats
test_sats_to_btc
test_require_command
test_state_overwrite
test_config_loads
test_cargo_path_dependency_helper_available
test_cargo_path_dependency_rejects_missing_manifest

echo ""
echo "════════════════════════════════════════"
echo "  Results: ${PASS} passed, ${FAIL} failed"
echo "════════════════════════════════════════"

# Cleanup
reset_state

if [[ $FAIL -gt 0 ]]; then
    exit 1
fi
