#!/usr/bin/env bash
# PR #{{PR_NAME}} reproduction for the bdk workspace.
# This target is Rust/Cargo-oriented; add the smallest PR-specific case under
# rust-repro/ or replace this script with the required workspace command.

set -euo pipefail

TOOLSET="${BDK_TOOLSET_DIR:-$(cd "$(dirname "$0")/../bdk-test-toolset" && pwd)}"
source "$TOOLSET/lib.sh"

run_test() {
    step "Validate bdk target"
    require_command cargo

    if [[ -f "$PWD/rust-repro/Cargo.toml" ]]; then
        cargo test --manifest-path "$PWD/rust-repro/Cargo.toml"
    else
        warn "No rust-repro/Cargo.toml exists yet; add the PR-specific test."
    fi

    done_test "PR #{{PR_NAME}}: bdk target completed"
}

run_test "$@"
