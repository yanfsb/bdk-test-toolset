#!/usr/bin/env bash
# PR #{{PR_NAME}} reproduction for bdk-tx.
# This target is Rust/Cargo-oriented; add the smallest PR-specific case under
# rust-repro/ or run targeted tests against BDK_TX_REPO.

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

# Override if testing against a specific checkout or worktree:
# BDK_TX_REPO="/path/to/bdk-tx"

run_test() {
    step "Validate bdk-tx target"
    require_command cargo

    if [[ -f "$PWD/rust-repro/Cargo.toml" ]]; then
        cargo test --manifest-path "$PWD/rust-repro/Cargo.toml"
    elif [[ -n "${BDK_TX_REPO:-}" && -f "$BDK_TX_REPO/Cargo.toml" ]]; then
        cargo test --manifest-path "$BDK_TX_REPO/Cargo.toml"
    else
        warn "No rust-repro/Cargo.toml or BDK_TX_REPO checkout found; add the PR-specific test."
    fi

    done_test "PR #{{PR_NAME}}: bdk-tx target completed"
}

run_test "$@"
