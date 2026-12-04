#!/usr/bin/env bash
# bdk-test-toolset CLI contract tests.
# These tests do not require Docker, Nigiri, or a BDK checkout.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
TOOLSET_DIR="$(dirname "$SCRIPT_DIR")"
CLI="$TOOLSET_DIR/bdk-test"

if ! command -v jq >/dev/null 2>&1; then
    echo "FAIL: jq is required for CLI contract tests" >&2
    exit 1
fi

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/bdk-test-cli.XXXXXX")"
trap 'rm -rf "$TMP_DIR"' EXIT

pass() { printf 'PASS %s\n' "$*"; }
fail() { printf 'FAIL %s\n' "$*" >&2; exit 1; }

bash -n "$CLI"

(
    cd "$TMP_DIR"
    "$CLI" new 123 --target bdk
)

REPRO_DIR="$TMP_DIR/bdk-pr123-repro"
[[ -f "$REPRO_DIR/bdk-test.json" ]] || fail "scaffold writes bdk-test.json"
jq -e '
    .schema_version == 1 and
    .repository == "bdk" and
    .pr_number == 123 and
    .wallet_name == "pr123"
' "$REPRO_DIR/bdk-test.json" >/dev/null || fail "manifest has the expected schema"
pass "scaffold writes a versioned manifest"

(
    cd "$TMP_DIR"
    BDK_REPO="$TMP_DIR/mock-bdk" "$CLI" new 124 --target bdk --rust >/dev/null
)
[[ -f "$TMP_DIR/bdk-pr124-repro/rust-repro/Cargo.toml" ]] || fail "bdk target writes a Rust repro"
grep -q 'bdk target' "$TMP_DIR/bdk-pr124-repro/repro.sh" \
    || fail "bdk target uses the bdk-oriented bash scaffold"
grep -q 'bdk_chain = { path = "../../mock-bdk/crates/chain" }' "$TMP_DIR/bdk-pr124-repro/rust-repro/Cargo.toml" \
    || fail "bdk target computes accurate relative path to bdk workspace crate"

# --crate selector for bdk target
(
    cd "$TMP_DIR"
    BDK_REPO="$TMP_DIR/mock-bdk" "$CLI" new 125 --target bdk --crate core --rust >/dev/null
)
grep -q 'bdk_core = { path = "../../mock-bdk/crates/core" }' "$TMP_DIR/bdk-pr125-repro/rust-repro/Cargo.toml" \
    || fail "bdk target --crate core selects bdk_core"
jq -e '.repository == "bdk" and .crate == "core"' "$TMP_DIR/bdk-pr125-repro/bdk-test.json" >/dev/null \
    || fail "bdk manifest records selected crate"

# bdk-tx and bdk-cli targets + unknown target rejection
(
    cd "$TMP_DIR"
    BDK_TX_REPO="$TMP_DIR/mock-bdk-tx" "$CLI" new 126 --target bdk-tx --rust >/dev/null
)
jq -e '.repository == "bdk-tx" and .pr_url == "https://github.com/bitcoindevkit/bdk-tx/pull/126"' "$TMP_DIR/bdk-pr126-repro/bdk-test.json" >/dev/null \
    || fail "bdk-tx manifest has expected repository and pr_url"
grep -q 'bdk_tx = { path = "../../mock-bdk-tx" }' "$TMP_DIR/bdk-pr126-repro/rust-repro/Cargo.toml" \
    || fail "bdk-tx Rust scaffold points to BDK_TX_REPO"
grep -q 'bdk-tx/pull/126' "$TMP_DIR/bdk-pr126-repro/notes/pr-126-review.md" \
    || fail "review notes template substitutes target repository"
grep -q 'Run report:' "$TMP_DIR/bdk-pr126-repro/notes/pr-126-review.md" \
    || fail "review notes template includes Run report field"

(
    cd "$TMP_DIR"
    "$CLI" new 127 --target bdk-cli >/dev/null
)
jq -e '.repository == "bdk-cli" and .pr_url == "https://github.com/bitcoindevkit/bdk-cli/pull/127"' "$TMP_DIR/bdk-pr127-repro/bdk-test.json" >/dev/null \
    || fail "bdk-cli manifest has expected repository and pr_url"

set +e
( cd "$TMP_DIR" && "$CLI" new 128 --target unknown-repo >/dev/null 2>&1 )
BAD_TARGET_RC=$?
set -e
[[ "$BAD_TARGET_RC" -ne 0 ]] || fail "unknown target must be rejected"

# bdk_wallet Rust scaffold uses h.balance() and resolves bdk-test-utils path
NEW_WALLET_OUT="$(cd "$TMP_DIR" && BDK_WALLET_REPO="$TMP_DIR/mock-wallet" "$CLI" new 129 --target bdk_wallet --rust)"
grep -q 'cd bdk-pr129-repro' <<<"$NEW_WALLET_OUT" || fail "Next steps prints valid cd path"
grep -q 'h\.balance()' "$TMP_DIR/bdk-pr129-repro/rust-repro/src/main.rs" \
    || fail "Rust scaffold uses h.balance() instead of unguarded Mutex access"
UTILS_PATH="$(awk -F'"' '/bdk-test-utils/ { print $2 }' "$TMP_DIR/bdk-pr129-repro/rust-repro/Cargo.toml")"
[[ -f "$TMP_DIR/bdk-pr129-repro/rust-repro/$UTILS_PATH/Cargo.toml" ]] \
    || fail "bdk-test-utils relative path resolves to real Cargo.toml ($UTILS_PATH)"

# Simulated nested repros/ layout: repro.sh finds lib.sh without BDK_TOOLSET_DIR
NESTED_BASE="$TMP_DIR/nested-layout"
mkdir -p "$NESTED_BASE/repros"
ln -s "$TOOLSET_DIR" "$NESTED_BASE/bdk-test-toolset"
(
    cd "$NESTED_BASE/repros"
    "$CLI" new 130 --target bdk >/dev/null
)
(
    unset BDK_TOOLSET_DIR
    cd "$NESTED_BASE/repros/bdk-pr130-repro"
    bash -c 'source <(sed -n "1,/^run_test()/p" repro.sh | sed "\$d"); declare -F assert_eq >/dev/null'
) || fail "repro.sh locates lib.sh from nested repros/ without BDK_TOOLSET_DIR"
pass "target-specific scaffolding, relative Rust paths, and nested repros/ lookup work"

INSPECT_JSON="$TMP_DIR/inspect.json"
RUST_BITCOIN_REPO="$TMP_DIR/mock-rb" "$CLI" --repro-dir "$REPRO_DIR" inspect --format json > "$INSPECT_JSON"
jq -e '
    .schema_version == 1 and
    .command == "inspect" and
    .manifest.present == true and
    .manifest.repository == "bdk" and
    .config.rust_bitcoin_repo != null and
    (.artifacts.repro_script | endswith("/repro.sh"))
' "$INSPECT_JSON" >/dev/null || fail "inspect emits the expected JSON contract"

# Linux NIGIRI_DIR default does not use macOS Library/Application Support
LINUX_HOME="$TMP_DIR/linux-home"
mkdir -p "$LINUX_HOME/.nigiri"
touch "$LINUX_HOME/.nigiri/docker-compose.yml"
LINUX_BIN="$TMP_DIR/linux-bin"
mkdir -p "$LINUX_BIN"
for tool in bash env awk sed grep head tr rm mkdir mktemp cat printf date dirname basename jq git cargo; do
    if p="$(command -v "$tool" 2>/dev/null)"; then
        ln -sf "$p" "$LINUX_BIN/$tool"
    fi
done
cat > "$LINUX_BIN/docker" <<'MOCKDOCKER'
#!/usr/bin/env bash
exit 0
MOCKDOCKER
chmod +x "$LINUX_BIN/docker"
LINUX_INSPECT="$TMP_DIR/linux-inspect.json"
env -u NIGIRI_DIR HOME="$LINUX_HOME" OSTYPE="linux-gnu" PATH="$LINUX_BIN" \
    "$CLI" --repro-dir "$REPRO_DIR" inspect --format json > "$LINUX_INSPECT"
jq -e '
    (.config.nigiri_dir | contains("Library/Application Support") | not) and
    .config.nigiri_strategy == "compose"
' "$LINUX_INSPECT" >/dev/null || fail "Linux NIGIRI_DIR default uses ~/.nigiri and detects compose"
pass "inspect emits JSON and uses OS-aware NIGIRI_DIR"

set +e
"$CLI" --format yaml inspect >/dev/null 2>&1
FORMAT_RC=$?
set -e
[[ "$FORMAT_RC" -eq 1 ]] || fail "invalid output formats are rejected"
pass "invalid output formats are rejected"

LINT_JSON="$TMP_DIR/lint.json"
"$CLI" --repro-dir "$REPRO_DIR" lint --format json > "$LINT_JSON"
jq -e '.command == "lint" and .exit_code == 0 and .status == "passed" and .errors == 0 and .warnings == 0' "$LINT_JSON" >/dev/null \
    || fail "lint emits a passing JSON result"
pass "lint emits JSON"

# Lint separates warnings (exit 0) from syntax errors (exit 1)
WARN_REPRO="$TMP_DIR/warn-repro"
mkdir -p "$WARN_REPRO"
cat > "$WARN_REPRO/repro.sh" <<'WARN_SCRIPT'
#!/usr/bin/env bash
echo "minimal standalone script"
WARN_SCRIPT
WARN_LINT_JSON="$TMP_DIR/warn-lint.json"
"$CLI" --repro-dir "$WARN_REPRO" lint --format json > "$WARN_LINT_JSON"
jq -e '.exit_code == 0 and .status == "passed" and .errors == 0 and .warnings >= 2' "$WARN_LINT_JSON" >/dev/null \
    || fail "lint passes with warnings when syntax is valid"
set +e
"$CLI" --repro-dir "$WARN_REPRO" lint --strict >/dev/null 2>&1
STRICT_RC=$?
set -e
[[ "$STRICT_RC" -eq 1 ]] || fail "lint --strict fails on warnings"

BAD_REPRO="$TMP_DIR/bad-repro"
mkdir -p "$BAD_REPRO"
cat > "$BAD_REPRO/repro.sh" <<'BAD_SCRIPT'
#!/usr/bin/env bash
if then
BAD_SCRIPT
BAD_LINT_JSON="$TMP_DIR/bad-lint.json"
set +e
"$CLI" --repro-dir "$BAD_REPRO" lint --format json > "$BAD_LINT_JSON"
BAD_RC=$?
set -e
[[ "$BAD_RC" -eq 1 ]] || fail "lint fails on syntax errors"
jq -e '.exit_code == 1 and .status == "failed" and .errors >= 1' "$BAD_LINT_JSON" >/dev/null \
    || fail "lint JSON reports syntax error count"
pass "lint separates WARN from FAIL and supports --strict"

# Doctor on an empty-like box (no docker, nigiri, bitcoind, bc; missing repos)
EMPTY_BIN="$TMP_DIR/empty-bin"
mkdir -p "$EMPTY_BIN"
for tool in bash env awk sed grep head tr rm mkdir mktemp cat printf date dirname basename jq git cargo; do
    if p="$(command -v "$tool" 2>/dev/null)"; then
        ln -sf "$p" "$EMPTY_BIN/$tool"
    fi
done
DOCTOR_JSON="$TMP_DIR/doctor.json"
set +e
PATH="$EMPTY_BIN" \
    BDK_REPO="$TMP_DIR/missing-bdk" \
    BDK_WALLET_REPO="$TMP_DIR/missing-wallet" \
    BDK_CLI_REPO="$TMP_DIR/missing-cli" \
    NIGIRI_DIR="$TMP_DIR/missing-nigiri" \
    "$CLI" doctor --format json > "$DOCTOR_JSON"
DOCTOR_RC=$?
set -e
[[ "$DOCTOR_RC" -eq 1 ]] || fail "doctor exits non-zero when no backend is available (got $DOCTOR_RC)"
jq -e '
    .schema_version == 1 and
    .command == "doctor" and
    .ready == false and
    .backend.selected == "unavailable" and
    .dependencies.docker == "missing" and
    .dependencies.bc == "missing" and
    .dependencies.bitcoind == "missing" and
    .paths.bdk_wallet_repo.status == "missing" and
    (.issues | map(contains("bitcoind_download")) | any)
' "$DOCTOR_JSON" >/dev/null || fail "doctor JSON reports missing dependencies, repos, and bitcoind_download hint"

# Unknown BDK_TEST_BACKEND is flagged as invalid (never silently treated as auto)
BAD_BACKEND_JSON="$TMP_DIR/doctor-bad-backend.json"
set +e
BDK_TEST_BACKEND=foobar "$CLI" doctor --format json > "$BAD_BACKEND_JSON"
BAD_BACKEND_RC=$?
set -e
[[ "$BAD_BACKEND_RC" -eq 1 ]] || fail "doctor exits non-zero for unknown BDK_TEST_BACKEND"
jq -e '.ready == false and .backend.strategy == "invalid" and (.issues | map(contains("foobar")) | any)' "$BAD_BACKEND_JSON" >/dev/null \
    || fail "doctor flags unknown BDK_TEST_BACKEND explicitly"
pass "doctor reports missing dependencies and invalid BDK_TEST_BACKEND cleanly without crashing"

# Status exits 0 without Docker/Nigiri (reports unavailable or bitcoind without crash)
STATUS_OUT="$(PATH="$EMPTY_BIN" BDK_TEST_CACHE_DIR="$TMP_DIR/empty-cache" NO_COLOR=1 "$CLI" status)"
grep -q 'Backend:  unavailable' <<<"$STATUS_OUT" || fail "status exits 0 and reports unavailable without Docker/bitcoind"
grep -q 'bitcoind_download' <<<"$STATUS_OUT" || fail "status mentions bitcoind_download when backend is unavailable"
pass "status exits 0 cleanly without Docker/Nigiri"

# Unknown flags must fail (never silently ignored)
for bad_cmd in \
    "new 500 --taget bdk-tx" \
    "--repro-dir $REPRO_DIR run --repot out.json" \
    "--repro-dir $REPRO_DIR lint --bogus" \
    "doctor --bogus" \
    "clean --bogus"; do
    set +e
    # shellcheck disable=SC2086
    ( cd "$TMP_DIR" && "$CLI" $bad_cmd >/dev/null 2>&1 )
    BAD_FLAG_RC=$?
    set -e
    [[ "$BAD_FLAG_RC" -ne 0 ]] || fail "unknown flag should fail: $bad_cmd"
done
pass "unknown flags are rejected across subcommands"

# Opt-in non-destructive checkout helper
REMOTE_REPO="$TMP_DIR/remote-wallet.git"
BASE_REPO="$TMP_DIR/base-wallet"
WORKTREE_PATH="$TMP_DIR/wt-pr42"
git init -q --bare "$REMOTE_REPO"
git init -q "$BASE_REPO"
git -C "$BASE_REPO" config user.email "test@example.com"
git -C "$BASE_REPO" config user.name "Test"
git -C "$BASE_REPO" config commit.gpgsign false
echo "base" > "$BASE_REPO/file.txt"
git -C "$BASE_REPO" add file.txt
git -C "$BASE_REPO" commit -q -m "base commit"
BASE_BRANCH="$(git -C "$BASE_REPO" rev-parse --abbrev-ref HEAD)"
BASE_SHA="$(git -C "$BASE_REPO" rev-parse HEAD)"
git -C "$BASE_REPO" remote add origin "$REMOTE_REPO"
git -C "$BASE_REPO" push -q origin "$BASE_BRANCH"

# Simulate PR #42 ref on remote
PR_SCRATCH="$TMP_DIR/pr-scratch"
git clone -q "$REMOTE_REPO" "$PR_SCRATCH"
git -C "$PR_SCRATCH" config user.email "test@example.com"
git -C "$PR_SCRATCH" config user.name "Test"
git -C "$PR_SCRATCH" config commit.gpgsign false
echo "pr42 change" >> "$PR_SCRATCH/file.txt"
git -C "$PR_SCRATCH" add file.txt
git -C "$PR_SCRATCH" commit -q -m "pr 42 commit"
PR_SHA="$(git -C "$PR_SCRATCH" rev-parse HEAD)"
git -C "$PR_SCRATCH" push -q origin "HEAD:refs/pull/42/head"

CHECKOUT_JSON="$TMP_DIR/checkout.json"
BDK_WALLET_REPO="$BASE_REPO" "$CLI" --format json checkout --repo bdk_wallet --pr 42 --worktree "$WORKTREE_PATH" > "$CHECKOUT_JSON"
jq -e --arg sha "$PR_SHA" '.command == "checkout" and .status == "created" and .sha == $sha' "$CHECKOUT_JSON" >/dev/null \
    || fail "checkout creates PR worktree at expected SHA"
# Second run is idempotent
CHECKOUT_JSON2="$TMP_DIR/checkout2.json"
BDK_WALLET_REPO="$BASE_REPO" "$CLI" --format json checkout --repo bdk_wallet --pr 42 --worktree "$WORKTREE_PATH" > "$CHECKOUT_JSON2"
jq -e --arg sha "$PR_SHA" '.status == "up-to-date" and .sha == $sha' "$CHECKOUT_JSON2" >/dev/null \
    || fail "checkout is idempotent on clean existing worktree"
# Dirty worktree fails safely
echo "dirty" >> "$WORKTREE_PATH/file.txt"
set +e
BDK_WALLET_REPO="$BASE_REPO" "$CLI" checkout --repo bdk_wallet --pr 42 --worktree "$WORKTREE_PATH" >/dev/null 2>&1
DIRTY_WT_RC=$?
set -e
[[ "$DIRTY_WT_RC" -ne 0 ]] || fail "checkout refuses dirty existing worktree"
# Original base repo remains clean and on original branch/SHA
[[ "$(git -C "$BASE_REPO" rev-parse --abbrev-ref HEAD)" == "$BASE_BRANCH" ]] || fail "base repo branch changed"
[[ "$(git -C "$BASE_REPO" rev-parse HEAD)" == "$BASE_SHA" ]] || fail "base repo SHA changed"
[[ -z "$(git -C "$BASE_REPO" status --porcelain)" ]] || fail "base repo became dirty"

# Checkout also works when base repo has uncommitted local changes and leaves them intact
echo "local wip" >> "$BASE_REPO/file.txt"
WORKTREE_PATH2="$TMP_DIR/wt-pr42-from-dirty-base"
BDK_WALLET_REPO="$BASE_REPO" "$CLI" checkout --repo bdk_wallet --pr 42 --worktree "$WORKTREE_PATH2" >/dev/null
[[ "$(git -C "$WORKTREE_PATH2" rev-parse HEAD)" == "$PR_SHA" ]] || fail "checkout from dirty base created worktree at expected SHA"
grep -q 'local wip' "$BASE_REPO/file.txt" || fail "checkout must preserve uncommitted changes in base repo"
git -C "$BASE_REPO" checkout -- file.txt
pass "opt-in checkout creates PR worktree non-destructively and idempotently (even from dirty base)"

cat > "$REPRO_DIR/repro.sh" <<'PASS_SCRIPT'
#!/usr/bin/env bash
set -euo pipefail
printf 'synthetic pass\n'
PASS_SCRIPT
chmod +x "$REPRO_DIR/repro.sh"

PASS_REPORT="$TMP_DIR/pass-report.json"
PASS_LOG="$TMP_DIR/pass.log"
BDK_WALLET_REPO="$BASE_REPO" "$CLI" --repro-dir "$REPRO_DIR" run --report "$PASS_REPORT" --log "$PASS_LOG" >/dev/null
jq -e --arg sha "$BASE_SHA" '
    .schema_version == 2 and
    .command == "run" and
    .status == "passed" and
    .exit_code == 0 and
    .script == "repro.sh" and
    .log_path != null and
    .toolset_version != "" and
    .checkouts.bdk_wallet.sha == $sha and
    .checkouts.bdk_wallet.dirty == false
' "$PASS_REPORT" >/dev/null || fail "run writes an enriched v2 passing report"
grep -q 'synthetic pass' "$PASS_LOG" || fail "run --log captures script output"
pass "run writes an enriched v2 passing report with checkout SHAs and log"

cat > "$REPRO_DIR/repro.sh" <<'FAIL_SCRIPT'
#!/usr/bin/env bash
set -euo pipefail
printf 'synthetic failure\n'
exit 7
FAIL_SCRIPT
chmod +x "$REPRO_DIR/repro.sh"

FAIL_REPORT="$TMP_DIR/fail-report.json"
set +e
"$CLI" --repro-dir "$REPRO_DIR" run --report "$FAIL_REPORT" >/dev/null 2>&1
RC=$?
set -e
[[ "$RC" -eq 7 ]] || fail "run preserves the repro exit code"
jq -e '.schema_version == 2 and .status == "failed" and .exit_code == 7' "$FAIL_REPORT" >/dev/null \
    || fail "run writes a failing report"

# Even without jq, run --report preserves exit code 7
NO_JQ_BIN="$TMP_DIR/no-jq-bin"
mkdir -p "$NO_JQ_BIN"
for tool in bash env awk sed grep head tr rm mkdir mktemp cat printf date dirname basename; do
    if p="$(command -v "$tool" 2>/dev/null)"; then
        ln -sf "$p" "$NO_JQ_BIN/$tool"
    fi
done
set +e
PATH="$NO_JQ_BIN" "$CLI" --repro-dir "$REPRO_DIR" run --report "$TMP_DIR/no-jq-report.json" >/dev/null 2>&1
NO_JQ_RUN_RC=$?
set -e
[[ "$NO_JQ_RUN_RC" -eq 7 ]] || fail "run --report preserves exit code 7 even when jq is missing (got $NO_JQ_RUN_RC)"
pass "run preserves failures with and without jq and writes v2 report"

PLAIN_OUTPUT="$(NO_COLOR=1 bash -c 'source "$1/lib.sh"; log plain-output' bash "$TOOLSET_DIR")"
[[ "$PLAIN_OUTPUT" != *$'\033['* ]] || fail "NO_COLOR suppresses ANSI output"
pass "NO_COLOR suppresses ANSI output"

# ─────────────────────────────────────────────────────────
# verify & ai_slop contract
# ─────────────────────────────────────────────────────────

VERIFY_DIR="$TMP_DIR/verify-pr611"
mkdir -p "$VERIFY_DIR/notes" "$VERIFY_DIR/.bdk-test"
cat > "$VERIFY_DIR/bdk-test.json" <<'EOF'
{
  "schema_version": 1,
  "repository": "bdk_wallet",
  "pr_number": 611,
  "pr_url": "https://github.com/bitcoindevkit/bdk_wallet/pull/611",
  "wallet_name": "pr611",
  "ai_slop": "low"
}
EOF
cat > "$VERIFY_DIR/repro.sh" <<EOF
#!/usr/bin/env bash
set -euo pipefail
source "${TOOLSET_DIR}/lib.sh"
run_test() {
    echo "verify repro ok"
}
run_test "\$@"
EOF
chmod +x "$VERIFY_DIR/repro.sh"
cat > "$VERIFY_DIR/notes/pr-611-review.md" <<'EOF'
# Review — bdk_wallet PR #611

## Identificação
- AI slop: low

## Code & style (BDK conventions)
- Checked error propagation and docs.
EOF
cat > "$VERIFY_DIR/notes/pr-611-comments.md" <<'EOF'
# Comments — bdk_wallet PR #611
tACK deadbeef
EOF

# inspect surfaces ai_slop when present in bdk-test.json
INSPECT_SLOP="$("$CLI" --repro-dir "$VERIFY_DIR" inspect --format json)"
jq -e '.manifest.ai_slop == "low"' <<<"$INSPECT_SLOP" >/dev/null \
    || fail "inspect JSON should include manifest.ai_slop"
pass "inspect surfaces ai_slop from bdk-test.json"

# verify passes without run.json when --require-run-report is not set
VERIFY_JSON="$("$CLI" --repro-dir "$VERIFY_DIR" verify --format json)"
jq -e '.schema_version == 1 and .command == "verify" and .status == "passed" and .exit_code == 0 and .errors == 0 and .ai_slop == "low"' <<<"$VERIFY_JSON" >/dev/null \
    || fail "verify JSON should pass on valid repro: $VERIFY_JSON"
pass "verify passes on valid review layout"

# verify --require-run-report fails when run.json is missing
set +e
"$CLI" --repro-dir "$VERIFY_DIR" verify --require-run-report --format json >/dev/null 2>&1
RC=$?
set -e
[[ "$RC" -ne 0 ]] || fail "verify --require-run-report must fail without .bdk-test/run.json"

# generate run.json via relative --repro-dir, --report, and --log from parent cwd
(
    cd "$TMP_DIR"
    "$CLI" --repro-dir "verify-pr611" run \
        --report "verify-pr611/.bdk-test/run.json" \
        --log "verify-pr611/.bdk-test/run.log" >/dev/null
)
[[ -f "$VERIFY_DIR/.bdk-test/run.json" ]] \
    || fail "relative --report must resolve against caller cwd, not nested inside repro-dir"
[[ -f "$VERIFY_DIR/.bdk-test/run.log" ]] \
    || fail "relative --log must resolve against caller cwd, not nested inside repro-dir"
[[ ! -e "$VERIFY_DIR/verify-pr611" ]] \
    || fail "relative --report/--log must not create nested repro-dir subdirectory"
VERIFY_RUN_JSON="$("$CLI" --repro-dir "$VERIFY_DIR" verify --require-run-report --format json)"
jq -e '.status == "passed" and .exit_code == 0 and .ai_slop == "low"' <<<"$VERIFY_RUN_JSON" >/dev/null \
    || fail "verify --require-run-report should pass after relative run --report: $VERIFY_RUN_JSON"
pass "run resolves relative --report/--log against caller cwd and verify validates v2 run.json"

# stray root notes.md fails verify
touch "$VERIFY_DIR/notes.md"
set +e
STRAY_OUT="$("$CLI" --repro-dir "$VERIFY_DIR" verify 2>&1)"
RC=$?
set -e
rm -f "$VERIFY_DIR/notes.md"
[[ "$RC" -ne 0 && "$STRAY_OUT" == *"stray notes.md"* ]] || fail "verify must reject stray root notes.md"
pass "verify rejects stray root notes.md"

# ai_slop mismatch between manifest and review fails verify
sed 's/AI slop: low/AI slop: high/' "$VERIFY_DIR/notes/pr-611-review.md" > "$VERIFY_DIR/notes/pr-611-review.md.tmp"
mv "$VERIFY_DIR/notes/pr-611-review.md.tmp" "$VERIFY_DIR/notes/pr-611-review.md"
set +e
MISMATCH_OUT="$("$CLI" --repro-dir "$VERIFY_DIR" verify 2>&1)"
RC=$?
set -e
[[ "$RC" -ne 0 && "$MISMATCH_OUT" == *"ai_slop mismatch"* ]] || fail "verify must reject ai_slop mismatch"
pass "verify detects ai_slop mismatch between manifest and review"

# invalid ai_slop fails verify
sed 's/AI slop: high/AI slop: bogus/' "$VERIFY_DIR/notes/pr-611-review.md" > "$VERIFY_DIR/notes/pr-611-review.md.tmp"
mv "$VERIFY_DIR/notes/pr-611-review.md.tmp" "$VERIFY_DIR/notes/pr-611-review.md"
set +e
INVALID_OUT="$("$CLI" --repro-dir "$VERIFY_DIR" verify 2>&1)"
RC=$?
set -e
[[ "$RC" -ne 0 && "$INVALID_OUT" == *"invalid AI slop value"* ]] || fail "verify must reject invalid ai_slop value"
pass "verify rejects invalid ai_slop values"

# missing Code & style section fails verify
cat > "$VERIFY_DIR/notes/pr-611-review.md" <<'EOF'
# Review — bdk_wallet PR #611
- AI slop: low
EOF
set +e
STYLE_OUT="$("$CLI" --repro-dir "$VERIFY_DIR" verify 2>&1)"
RC=$?
set -e
[[ "$RC" -ne 0 && "$STYLE_OUT" == *"Code & style"* ]] || fail "verify must require Code & style section"
pass "verify requires Code & style section in review notes"

echo "CLI contract tests passed"
