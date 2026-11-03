#!/usr/bin/env bash
# bdk-test-toolset CLI contract tests.
# These tests do not require Docker, Nigiri, or a BDK checkout.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
TOOLSET_DIR="$(dirname "$SCRIPT_DIR")"
CLI="$TOOLSET_DIR/bdk-test"

if ! command -v jq >/dev/null 2>&1; then
    echo "SKIP: jq is required for CLI contract tests" >&2
    exit 0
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
    "$CLI" new 124 --target bdk --rust >/dev/null
)
[[ -f "$TMP_DIR/bdk-pr124-repro/rust-repro/Cargo.toml" ]] || fail "bdk target writes a Rust repro"
grep -q 'bdk target' "$TMP_DIR/bdk-pr124-repro/repro.sh" \
    || fail "bdk target uses the bdk-oriented bash scaffold"
grep -q 'bdk_chain.*../../../../bdk/crates/chain' "$TMP_DIR/bdk-pr124-repro/rust-repro/Cargo.toml" \
    || fail "bdk target uses the bdk workspace dependency"
pass "target-specific Rust scaffolding works"

INSPECT_JSON="$TMP_DIR/inspect.json"
"$CLI" --repro-dir "$REPRO_DIR" inspect --format json > "$INSPECT_JSON"
jq -e '
    .schema_version == 1 and
    .command == "inspect" and
    .manifest.present == true and
    .manifest.repository == "bdk" and
    (.artifacts.repro_script | endswith("/repro.sh"))
' "$INSPECT_JSON" >/dev/null || fail "inspect emits the expected JSON contract"
pass "inspect emits JSON"

set +e
"$CLI" --format yaml inspect >/dev/null 2>&1
FORMAT_RC=$?
set -e
[[ "$FORMAT_RC" -eq 1 ]] || fail "invalid output formats are rejected"
pass "invalid output formats are rejected"

LINT_JSON="$TMP_DIR/lint.json"
"$CLI" --repro-dir "$REPRO_DIR" lint --format json > "$LINT_JSON"
jq -e '.command == "lint" and .exit_code == 0 and .status == "passed"' "$LINT_JSON" >/dev/null \
    || fail "lint emits a passing JSON result"
pass "lint emits JSON"

cat > "$REPRO_DIR/repro.sh" <<'PASS_SCRIPT'
#!/usr/bin/env bash
set -euo pipefail
printf 'synthetic pass\n'
PASS_SCRIPT
chmod +x "$REPRO_DIR/repro.sh"

PASS_REPORT="$TMP_DIR/pass-report.json"
"$CLI" --repro-dir "$REPRO_DIR" run --report "$PASS_REPORT" >/dev/null
jq -e '.command == "run" and .status == "passed" and .exit_code == 0' "$PASS_REPORT" >/dev/null \
    || fail "run writes a passing report"
pass "run writes a passing report"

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
jq -e '.status == "failed" and .exit_code == 7' "$FAIL_REPORT" >/dev/null \
    || fail "run writes a failing report"
pass "run preserves failures and writes a report"

PLAIN_OUTPUT="$(NO_COLOR=1 bash -c 'source "$1/lib.sh"; log plain-output' bash "$TOOLSET_DIR")"
[[ "$PLAIN_OUTPUT" != *$'\033['* ]] || fail "NO_COLOR suppresses ANSI output"
pass "NO_COLOR suppresses ANSI output"

echo "CLI contract tests passed"
