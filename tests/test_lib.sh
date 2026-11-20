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

    if expect_pass assert_gt "0.00001200" "0.00000500"; then
        green "assert_gt passes on float comparison"
    else
        red "assert_gt failed on float comparison"
    fi

    if expect_pass assert_gt "4294967295" "4294967293"; then
        green "assert_gt passes on large u32 comparison"
    else
        red "assert_gt failed on large u32 comparison"
    fi

    if expect_pass assert_gt "-5" "-10"; then
        green "assert_gt passes on negative integer comparison"
    else
        red "assert_gt failed on negative integer comparison"
    fi

    if expect_fail assert_gt "10" "100"; then
        green "assert_gt fails when actual <= threshold"
    else
        red "assert_gt should have failed when actual <= threshold"
    fi

    if expect_fail assert_gt "0.00000500" "0.00000500"; then
        green "assert_gt fails when float values are equal"
    else
        red "assert_gt should have failed when float values are equal"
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

    sats="$(btc_to_sats 0.08)"
    if [[ "$sats" == "8000000" ]]; then
        green "btc_to_sats 0.08 -> 8000000 (no octal bug)"
    else
        red "btc_to_sats 0.08 -> $sats (expected 8000000)"
    fi

    sats="$(btc_to_sats 0.00000001)"
    if [[ "$sats" == "1" ]]; then
        green "btc_to_sats 0.00000001 -> 1"
    else
        red "btc_to_sats 0.00000001 -> $sats (expected 1)"
    fi

    sats="$(btc_to_sats .5)"
    if [[ "$sats" == "50000000" ]]; then
        green "btc_to_sats .5 -> 50000000"
    else
        red "btc_to_sats .5 -> $sats (expected 50000000)"
    fi

    if expect_fail btc_to_sats "not_a_number"; then
        green "btc_to_sats rejects invalid input"
    else
        red "btc_to_sats should reject invalid input"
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

    btc="$(sats_to_btc 1)"
    if [[ "$btc" == "0.00000001" ]]; then
        green "sats_to_btc 1 -> 0.00000001"
    else
        red "sats_to_btc 1 -> $btc (expected 0.00000001)"
    fi

    btc="$(sats_to_btc 0)"
    if [[ "$btc" == "0.00000000" ]]; then
        green "sats_to_btc 0 -> 0.00000000"
    else
        red "sats_to_btc 0 -> $btc (expected 0.00000000)"
    fi
}

test_wait_for_without_bc() {
    local no_bc_bin
    no_bc_bin="$(mktemp -d "${TMPDIR:-/tmp}/bdk-no-bc.XXXXXX")"
    local tool p
    for tool in bash env awk sed grep head tr rm mkdir mktemp cat printf date sleep dirname basename touch; do
        if p="$(command -v "$tool" 2>/dev/null)"; then
            ln -sf "$p" "$no_bc_bin/$tool"
        fi
    done

    local marker="$no_bc_bin/ready"
    if ( PATH="$no_bc_bin"; source "$TOOLSET_DIR/lib.sh" 2>/dev/null; touch "$marker"; wait_for "test -f '$marker'" 1 0.1 ); then
        green "wait_for succeeds without bc in PATH"
    else
        red "wait_for failed when bc is absent from PATH"
    fi

    if ( PATH="$no_bc_bin"; source "$TOOLSET_DIR/lib.sh" 2>/dev/null; wait_for "false" 0.2 0.1 ) 2>/dev/null; then
        red "wait_for should time out and fail on false condition without bc"
    else
        green "wait_for times out cleanly without bc in PATH"
    fi

    rm -rf "$no_bc_bin"
}

test_is_git_repo_and_worktree() {
    local tmp_git
    tmp_git="$(mktemp -d "${TMPDIR:-/tmp}/bdk-wt-test.XXXXXX")"
    local main_repo="$tmp_git/main-repo"
    local wt_repo="$tmp_git/wt-repo"
    local plain_dir="$tmp_git/plain-dir"
    mkdir -p "$main_repo/subdir" "$plain_dir"

    git -C "$main_repo" init -q
    git -C "$main_repo" config user.email "test@example.com"
    git -C "$main_repo" config user.name "Test"
    git -C "$main_repo" config commit.gpgsign false
    touch "$main_repo/README.md"
    git -C "$main_repo" add README.md
    git -C "$main_repo" commit -q -m "init"
    git -C "$main_repo" worktree add -q --detach "$wt_repo" HEAD

    if [[ -f "$wt_repo/.git" ]]; then
        green "git worktree created with .git file"
    else
        red "expected $wt_repo/.git to be a regular file"
    fi

    if expect_pass _is_git_repo "$main_repo"; then
        green "_is_git_repo accepts standard git clone"
    else
        red "_is_git_repo rejected standard git clone"
    fi

    if expect_pass _is_git_repo "$wt_repo"; then
        green "_is_git_repo accepts git worktree"
    else
        red "_is_git_repo rejected git worktree"
    fi

    if expect_fail _is_git_repo "$plain_dir"; then
        green "_is_git_repo rejects non-git directory"
    else
        red "_is_git_repo should reject non-git directory"
    fi

    if expect_fail _is_git_repo "$main_repo/subdir"; then
        green "_is_git_repo rejects non-root subdirectory of git repo"
    else
        red "_is_git_repo should reject non-root subdirectory"
    fi

    git -C "$main_repo" worktree remove --force "$wt_repo" 2>/dev/null || true
    rm -rf "$tmp_git"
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

test_save_state_special_chars() {
    reset_state
    source "$TOOLSET_DIR/lib.sh"

    local tricky="foo|bar&baz\\qux'quoted"
    local tricky2="second|val&with\\slash'and spaces"

    save_state "TRICKY_KEY" "$tricky"
    local val
    val="$(load_state "TRICKY_KEY")"
    if [[ "$val" == "$tricky" ]]; then
        green "save_state preserves |, &, \\, and ' on initial write"
    else
        red "save_state special chars initial: expected '${tricky}', got '${val}'"
    fi

    save_state "TRICKY_KEY" "$tricky2"
    val="$(load_state "TRICKY_KEY")"
    if [[ "$val" == "$tricky2" ]]; then
        green "save_state preserves |, &, \\, and ' on overwrite"
    else
        red "save_state special chars overwrite: expected '${tricky2}', got '${val}'"
    fi
}

test_default_nigiri_dir_os_aware() {
    local tmp_home
    tmp_home="$(mktemp -d "${TMPDIR:-/tmp}/bdk-nigiri-dir.XXXXXX")"

    local darwin_dir linux_default_dir linux_xdg_dir
    darwin_dir="$(HOME="$tmp_home" OSTYPE="darwin23" bash -c 'source "$1/config"; _bdk_default_nigiri_dir' _ "$TOOLSET_DIR")"
    if [[ "$darwin_dir" == "${tmp_home}/Library/Application Support/Nigiri" ]]; then
        green "_bdk_default_nigiri_dir selects macOS Application Support on darwin23"
    else
        red "_bdk_default_nigiri_dir darwin23: got '${darwin_dir}'"
    fi

    linux_default_dir="$(HOME="$tmp_home" XDG_DATA_HOME="${tmp_home}/xdg" OSTYPE="linux-gnu" bash -c 'source "$1/config"; _bdk_default_nigiri_dir' _ "$TOOLSET_DIR")"
    if [[ "$linux_default_dir" == "${tmp_home}/.nigiri" ]]; then
        green "_bdk_default_nigiri_dir falls back to ~/.nigiri on linux-gnu"
    else
        red "_bdk_default_nigiri_dir linux-gnu fallback: got '${linux_default_dir}'"
    fi

    mkdir -p "${tmp_home}/xdg/nigiri"
    touch "${tmp_home}/xdg/nigiri/docker-compose.yml"
    linux_xdg_dir="$(HOME="$tmp_home" XDG_DATA_HOME="${tmp_home}/xdg" OSTYPE="linux-gnu" bash -c 'source "$1/config"; _bdk_default_nigiri_dir' _ "$TOOLSET_DIR")"
    if [[ "$linux_xdg_dir" == "${tmp_home}/xdg/nigiri" ]]; then
        green "_bdk_default_nigiri_dir selects XDG nigiri dir when docker-compose.yml exists"
    else
        red "_bdk_default_nigiri_dir linux-gnu XDG: got '${linux_xdg_dir}'"
    fi

    rm -rf "$tmp_home"
}

test_backend_detect_nonfatal_and_bitcoind() {
    local tmp_env
    tmp_env="$(mktemp -d "${TMPDIR:-/tmp}/bdk-backend-test.XXXXXX")"
    local bare_bin="${tmp_env}/bare_bin"
    local mock_bin="${tmp_env}/mock_bin"
    local cache_dir="${tmp_env}/cache"
    mkdir -p "$bare_bin" "$mock_bin" "$cache_dir"

    local tool p
    for tool in bash env awk sed grep head tr rm mkdir mktemp cat printf date sleep dirname basename touch readlink; do
        if p="$(command -v "$tool" 2>/dev/null)"; then
            ln -sf "$p" "${bare_bin}/${tool}"
            ln -sf "$p" "${mock_bin}/${tool}"
        fi
    done

    # Case 1: neither docker/nigiri nor bitcoind in PATH -> non-fatal unavailable
    local res_unavail
    res_unavail="$(
        PATH="$bare_bin" \
        BDK_TEST_BACKEND="auto" \
        BITCOIND_BIN="" \
        BITCOIN_CLI_BIN="" \
        BDK_TEST_CACHE_DIR="$cache_dir" \
        NIGIRI_DIR="${tmp_env}/no-nigiri" \
        bash -c '
            source "$1/lib.sh" 2>/dev/null
            _backend_detect
            nigiri_down >/dev/null 2>&1
            printf "%s|%s|%s" "$_BACKEND" "$_BACKEND_STRATEGY" "$_NIGIRI_STRATEGY"
        ' _ "$TOOLSET_DIR"
    )"
    if [[ "$res_unavail" == "unavailable|unavailable|unavailable" ]]; then
        green "_backend_detect is non-fatal (unavailable) and nigiri_down exits 0"
    else
        red "_backend_detect unavailable case: got '${res_unavail}'"
    fi

    # Case 2: BDK_TEST_BACKEND=bitcoind with bitcoind + bitcoin-cli in PATH
    printf '#!/usr/bin/env bash\nexit 0\n' > "${mock_bin}/bitcoind"
    printf '#!/usr/bin/env bash\nexit 0\n' > "${mock_bin}/bitcoin-cli"
    chmod +x "${mock_bin}/bitcoind" "${mock_bin}/bitcoin-cli"

    local res_bitcoind
    res_bitcoind="$(
        PATH="$mock_bin" \
        BDK_TEST_BACKEND="bitcoind" \
        BITCOIND_BIN="" \
        BITCOIN_CLI_BIN="" \
        BDK_TEST_CACHE_DIR="$cache_dir" \
        bash -c '
            source "$1/lib.sh" 2>/dev/null
            _backend_detect
            printf "%s|%s|%s" "$_BACKEND" "$_BACKEND_STRATEGY" "$_NIGIRI_STRATEGY"
        ' _ "$TOOLSET_DIR"
    )"
    if [[ "$res_bitcoind" == "bitcoind|binary|bitcoind" ]]; then
        green "_backend_detect selects bitcoind (binary) when BDK_TEST_BACKEND=bitcoind"
    else
        red "_backend_detect bitcoind case: got '${res_bitcoind}'"
    fi

    # Case 3: cached bitcoind binaries discovered when not in PATH
    mkdir -p "${cache_dir}/bitcoin/bin"
    cp "${mock_bin}/bitcoind" "${cache_dir}/bitcoin/bin/bitcoind"
    cp "${mock_bin}/bitcoin-cli" "${cache_dir}/bitcoin/bin/bitcoin-cli"

    local res_cached
    res_cached="$(
        PATH="$bare_bin" \
        BDK_TEST_BACKEND="auto" \
        BITCOIND_BIN="" \
        BITCOIN_CLI_BIN="" \
        BDK_TEST_CACHE_DIR="$cache_dir" \
        bash -c '
            source "$1/lib.sh" 2>/dev/null
            _backend_detect
            printf "%s|%s|%s" "$_BACKEND" "$_BACKEND_STRATEGY" "$_NIGIRI_STRATEGY"
        ' _ "$TOOLSET_DIR"
    )"
    if [[ "$res_cached" == "bitcoind|cached|bitcoind" ]]; then
        green "_backend_detect discovers cached bitcoind binaries in BDK_TEST_CACHE_DIR"
    else
        red "_backend_detect cached bitcoind case: got '${res_cached}'"
    fi

    if ( export BDK_TEST_BACKEND="foobar"; source "$TOOLSET_DIR/lib.sh" 2>/dev/null; _backend_require ) >/dev/null 2>&1; then
        red "_backend_require should reject unknown BDK_TEST_BACKEND"
    else
        green "_backend_require rejects unknown BDK_TEST_BACKEND"
    fi

    if expect_fail bdk_cli_build_source --bogus-flag; then
        green "bdk_cli_build_source rejects unknown options"
    else
        red "bdk_cli_build_source should reject unknown options"
    fi

    rm -rf "$tmp_env"
}

test_bdk_cli_version_and_wallet_init() {
    local tmp_cli
    tmp_cli="$(mktemp -d "${TMPDIR:-/tmp}/bdk-cli-mock.XXXXXX")"
    local old_bin="${tmp_cli}/bdk-cli-2"
    local new_bin="${tmp_cli}/bdk-cli-4"
    local args_log="${tmp_cli}/config-args.log"
    local test_state="${tmp_cli}/state.env"
    local test_datadir="${tmp_cli}/bdk-data"

    cat > "$old_bin" <<'EOF'
#!/usr/bin/env bash
if [[ "${1:-}" == "--version" ]]; then
    echo "bdk-cli 2.0.0"
    exit 0
fi
exit 0
EOF
    chmod +x "$old_bin"

    cat > "$new_bin" <<EOF
#!/usr/bin/env bash
if [[ "\${1:-}" == "--version" ]]; then
    echo "bdk-cli 4.0.0"
    exit 0
fi
# Strip global flags: --datadir <dir> -n <net>
while [[ \$# -gt 0 ]]; do
    case "\$1" in
        --datadir|-n) shift 2 ;;
        *) break ;;
    esac
done
case "\${1:-}" in
    key)
        shift
        case "\${1:-}" in
            generate)
                printf '{"xprv":"tprv8ZgxMBicQKsPeMockSecretRootKey1234567890"}\n'
                ;;
            derive)
                shift
                has_dpath=0
                while [[ \$# -gt 0 ]]; do
                    case "\$1" in
                        --path)
                            echo "ERROR: legacy --path is not supported in bdk-cli 4.0; use --derivation_path" >&2
                            exit 2
                            ;;
                        --derivation_path|-p) has_dpath=1; shift 2 ;;
                        --xprv|-x) shift 2 ;;
                        *) shift ;;
                    esac
                done
                if (( has_dpath != 1 )); then
                    echo "ERROR: missing --derivation_path" >&2
                    exit 2
                fi
                printf '{"xprv":"[5904ab84/84'\''/1'\''/0'\'']tprv8ZgxMBicQKsPeMockDerivedKey9876543210/*"}\n'
                ;;
        esac
        ;;
    wallet)
        shift
        while [[ \$# -gt 0 ]]; do
            case "\$1" in
                --wallet) shift 2 ;;
                *) break ;;
            esac
        done
        case "\${1:-}" in
            config)
                shift
                printf '%s\n' "\$@" > "${args_log}"
                has_ext=0
                has_int=0
                while [[ \$# -gt 0 ]]; do
                    case "\$1" in
                        --descriptor|--change_descriptor)
                            echo "ERROR: legacy flag \$1 is not supported in bdk-cli 4.0" >&2
                            exit 1
                            ;;
                        --ext-descriptor) has_ext=1; shift 2 ;;
                        --int-descriptor) has_int=1; shift 2 ;;
                        --client-type|--database-type|--url|--basic-auth) shift 2 ;;
                        --force) shift ;;
                        *) shift ;;
                    esac
                done
                if (( has_ext == 1 && has_int == 1 )); then
                    exit 0
                fi
                echo "ERROR: missing --ext-descriptor or --int-descriptor" >&2
                exit 1
                ;;
            new_address)
                printf '{"address":"bcrt1qmockaddress00000000000000000000000000"}\n'
                ;;
        esac
        ;;
esac
EOF
    chmod +x "$new_bin"

    if ( export BDK_BIN="$old_bin" BDK_CLI_MODE="binary" STATE_FILE="$test_state"; source "$TOOLSET_DIR/lib.sh" 2>/dev/null; _bdk_cli_check_version ) 2>/dev/null; then
        red "_bdk_cli_check_version should reject bdk-cli 2.0.0"
    else
        green "_bdk_cli_check_version rejects bdk-cli < 3.0.0 (2.0.0)"
    fi

    if ( export BDK_BIN="$new_bin" BDK_CLI_MODE="binary" STATE_FILE="$test_state"; source "$TOOLSET_DIR/lib.sh" 2>/dev/null; bdk_cli_ensure ) >/dev/null 2>&1; then
        green "_bdk_cli_check_version + bdk_cli_ensure accepts bdk-cli 4.0.0"
    else
        red "_bdk_cli_check_version should accept bdk-cli 4.0.0"
    fi

    local init_output
    if init_output="$(
        BDK_BIN="$new_bin" \
        BDK_CLI_MODE="binary" \
        WALLET_NAME="mock_wallet" \
        STATE_FILE="$test_state" \
        BDK_DATADIR="$test_datadir" \
        bash -c 'source "$1/lib.sh"; bdk_wallet_init' _ "$TOOLSET_DIR" 2>&1
    )"; then
        green "bdk_wallet_init succeeds with bdk-cli 4.0.0 (--ext-descriptor / --int-descriptor)"
    else
        red "bdk_wallet_init failed with mock bdk-cli 4.0.0: ${init_output}"
    fi

    if grep -q -- '--ext-descriptor' "$args_log" && grep -q -- '--int-descriptor' "$args_log" && ! grep -q '/\*/' "$args_log"; then
        green "bdk_wallet_init passes valid --ext-descriptor and --int-descriptor (no double wildcard)"
    else
        red "bdk_wallet_init did not pass expected descriptor flags"
    fi

    if [[ "$init_output" != *"tprv"* && "$init_output" != *"xprv"* && "$init_output" == *"[REDACTED]"* ]]; then
        green "bdk_wallet_init redacts tprv/xprv from stdout/stderr"
    else
        red "bdk_wallet_init leaked secret key or did not redact: ${init_output}"
    fi

    rm -rf "$tmp_cli"
}

test_canonical_file_path_symlink() {
    source "$TOOLSET_DIR/lib.sh"

    local tmp_sym
    tmp_sym="$(mktemp -d "${TMPDIR:-/tmp}/bdk-canon.XXXXXX")"
    mkdir -p "${tmp_sym}/real_dir"
    touch "${tmp_sym}/real_dir/Cargo.toml"
    ln -s "${tmp_sym}/real_dir" "${tmp_sym}/link_dir"
    ln -s "${tmp_sym}/real_dir/Cargo.toml" "${tmp_sym}/link_Cargo.toml"

    local expected real_from_dir_link real_from_file_link
    expected="$(cd "${tmp_sym}/real_dir" && pwd -P)/Cargo.toml"
    real_from_dir_link="$(_canonical_file_path "${tmp_sym}/link_dir/Cargo.toml")"
    real_from_file_link="$(_canonical_file_path "${tmp_sym}/link_Cargo.toml")"

    if [[ "$real_from_dir_link" == "$expected" ]]; then
        green "_canonical_file_path resolves directory symlinks"
    else
        red "_canonical_file_path dir symlink: expected '${expected}', got '${real_from_dir_link}'"
    fi

    if [[ "$real_from_file_link" == "$expected" ]]; then
        green "_canonical_file_path resolves file symlinks"
    else
        red "_canonical_file_path file symlink: expected '${expected}', got '${real_from_file_link}'"
    fi

    rm -rf "$tmp_sym"
}

test_wait_for_safe_argv() {
    if expect_pass wait_for --timeout 1 --interval 0.1 -- true; then
        green "wait_for --timeout 1 --interval 0.1 -- true succeeds"
    else
        red "wait_for safe argv form failed for true"
    fi

    if expect_fail wait_for --timeout 0.2 --interval 0.1 -- false; then
        green "wait_for --timeout 0.2 --interval 0.1 -- false times out cleanly"
    else
        red "wait_for safe argv form should have failed for false"
    fi
}

test_live_bitcoind_backend() {
    if ! command -v bitcoind &>/dev/null || ! command -v bitcoin-cli &>/dev/null; then
        printf "\033[1;33mSKIP\033[0m live bitcoind backend test (bitcoind/bitcoin-cli not installed)\n"
        return 0
    fi

    local tmp_btc
    tmp_btc="$(mktemp -d "${TMPDIR:-/tmp}/bdk-live-bitcoind.XXXXXX")"
    local live_rpc_port=19443
    local live_p2p_port=19444

    if (
        export BDK_TEST_BACKEND="bitcoind"
        export BITCOIND_DATADIR="${tmp_btc}/datadir"
        export BITCOIND_P2P_PORT="$live_p2p_port"
        export BITCOIND_MINER_WALLET="bdk_test_live_miner"
        export RPC_PORT="$live_rpc_port"
        export RPC_USER="bdktest"
        export RPC_PASS="bdkpass"
        export STATE_FILE="${tmp_btc}/state.env"

        source "$TOOLSET_DIR/lib.sh"
        trap 'nigiri_down --purge >/dev/null 2>&1 || true; rm -rf "${tmp_btc:?}"' EXIT

        nigiri_up >/dev/null

        local chain blocks_before blocks_after recv_addr
        chain="$(nigiri_rpc getblockchaininfo | jq -r '.chain')"
        assert_eq "$chain" "regtest" "live bitcoind chain"

        blocks_before="$(nigiri_rpc getblockcount)"
        assert_gt "$blocks_before" "100" "initial regtest blocks >= 101"

        recv_addr="$(_bitcoind_wallet_rpc getnewaddress)"
        nigiri_faucet "$recv_addr" "0.5" >/dev/null

        blocks_after="$(nigiri_rpc getblockcount)"
        assert_gt "$blocks_after" "$blocks_before" "faucet mined confirmation block"

        local before_mine="$blocks_after"
        nigiri_mine 1 >/dev/null
        local after_mine
        after_mine="$(nigiri_rpc getblockcount)"
        assert_eq "$after_mine" "$((before_mine + 1))" "nigiri_mine 1 incremented height"

        nigiri_down --purge >/dev/null
        [[ ! -d "$BITCOIND_DATADIR" ]] || fail "BITCOIND_DATADIR was not purged"
    ) 2>&1; then
        green "live bitcoind backend: nigiri_up -> rpc -> faucet -> mine -> down --purge"
    else
        red "live bitcoind backend integration test failed"
    fi

    rm -rf "$tmp_btc"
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

    if [[ -n "${BDK_TX_REPO:-}" ]]; then
        green "BDK_TX_REPO is set: ${BDK_TX_REPO}"
    else
        red "BDK_TX_REPO is not set"
    fi

    if [[ -n "${BDK_TEST_BACKEND:-}" ]]; then
        green "BDK_TEST_BACKEND default is set: ${BDK_TEST_BACKEND}"
    else
        red "BDK_TEST_BACKEND default is not set"
    fi

    if [[ -n "${RPC_USER:-}" ]]; then
        green "RPC_USER default is set"
    else
        red "RPC_USER default is not set"
    fi

    if ! grep -q 'www/btc/bdk-repos' "$TOOLSET_DIR/config"; then
        green "config contains no hardcoded personal paths"
    else
        red "config still contains hardcoded personal paths"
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

test_bdk_cli_build_source_patch_isolation() {
    local tmp_patch
    tmp_patch="$(mktemp -d "${TMPDIR:-/tmp}/bdk-patch-iso.XXXXXX")"
    local wallet_repo="${tmp_patch}/bdk_wallet"
    local cli_repo="${tmp_patch}/bdk-cli"
    local work_dir="${tmp_patch}/repro"
    local mock_bin="${tmp_patch}/bin"
    local patch_file="${tmp_patch}/fix.patch"
    mkdir -p "$wallet_repo" "$cli_repo" "$work_dir" "$mock_bin"

    # Minimal git repo for wallet_repo
    git -C "$wallet_repo" init -q
    git -C "$wallet_repo" config user.email "test@example.com"
    git -C "$wallet_repo" config user.name "Test"
    git -C "$wallet_repo" config commit.gpgsign false
    printf '[package]\nname = "bdk_wallet"\nversion = "1.0.0"\n' > "${wallet_repo}/Cargo.toml"
    git -C "$wallet_repo" add Cargo.toml
    git -C "$wallet_repo" commit -q -m "init wallet"

    # Minimal git repo for cli_repo
    git -C "$cli_repo" init -q
    git -C "$cli_repo" config user.email "test@example.com"
    git -C "$cli_repo" config user.name "Test"
    git -C "$cli_repo" config commit.gpgsign false
    printf '[package]\nname = "bdk-cli"\nversion = "4.0.0"\n' > "${cli_repo}/Cargo.toml"
    printf 'original\n' > "${cli_repo}/README.txt"
    git -C "$cli_repo" add Cargo.toml README.txt
    git -C "$cli_repo" commit -q -m "init cli"

    # Create a real patch against cli_repo
    printf 'patched\n' > "${cli_repo}/README.txt"
    git -C "$cli_repo" diff > "$patch_file"
    git -C "$cli_repo" checkout -- README.txt

    # Mock cargo that verifies the patch was applied in the worktree and emits a fake binary
    cat > "${mock_bin}/cargo" <<'EOF'
#!/usr/bin/env bash
cmd="${1:-}"
shift || true
manifest=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        --manifest-path) manifest="$2"; shift 2 ;;
        *) shift ;;
    esac
done
case "$cmd" in
    metadata)
        printf '{"packages":[{"name":"bdk_wallet","version":"1.0.0","manifest_path":"%s"}]}\n' "$BDK_WALLET_MANIFEST"
        ;;
    update)
        exit 0
        ;;
    build)
        wt_dir="$(dirname "$manifest")"
        grep -q '^patched$' "${wt_dir}/README.txt" || exit 1
        mkdir -p "${wt_dir}/target/debug"
        printf '#!/usr/bin/env bash\necho "bdk-cli 4.0.0"\n' > "${wt_dir}/target/debug/bdk-cli"
        chmod +x "${wt_dir}/target/debug/bdk-cli"
        exit 0
        ;;
esac
EOF
    chmod +x "${mock_bin}/cargo"

    local wallet_manifest_canon
    wallet_manifest_canon="$(cd "$wallet_repo" && pwd -P)/Cargo.toml"

    if (
        cd "$work_dir"
        PATH="${mock_bin}:${PATH}" \
        BDK_WALLET_REPO="$wallet_repo" \
        BDK_CLI_REPO="$cli_repo" \
        BDK_WALLET_MANIFEST="$wallet_manifest_canon" \
        STATE_FILE="${work_dir}/state.env" \
        bash -c 'source "$1/lib.sh"; bdk_cli_build_source --patch "$2"' _ "$TOOLSET_DIR" "$patch_file"
    ) >/dev/null 2>&1; then
        local cli_status wt_count
        cli_status="$(git -C "$cli_repo" status --porcelain)"
        wt_count="$(git -C "$cli_repo" worktree list --porcelain | grep -c '^worktree ')"
        if [[ -z "$cli_status" && "$wt_count" -eq 1 && -x "${work_dir}/.data/bin/bdk-cli" ]]; then
            green "bdk_cli_build_source --patch isolates patch in temp worktree and leaves cli_repo clean"
        else
            red "bdk_cli_build_source --patch left dirty repo (status='${cli_status}', worktrees=${wt_count})"
        fi
    else
        red "bdk_cli_build_source --patch failed with mock cargo"
    fi

    rm -rf "$tmp_patch"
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
test_wait_for_without_bc
test_wait_for_safe_argv
test_is_git_repo_and_worktree
test_require_command
test_state_overwrite
test_save_state_special_chars
test_default_nigiri_dir_os_aware
test_backend_detect_nonfatal_and_bitcoind
test_bdk_cli_version_and_wallet_init
test_bdk_cli_build_source_patch_isolation
test_canonical_file_path_symlink
test_config_loads
test_cargo_path_dependency_helper_available
test_cargo_path_dependency_rejects_missing_manifest
test_live_bitcoind_backend

echo ""
echo "════════════════════════════════════════"
echo "  Results: ${PASS} passed, ${FAIL} failed"
echo "════════════════════════════════════════"

# Cleanup
reset_state

if [[ $FAIL -gt 0 ]]; then
    exit 1
fi
