#!/usr/bin/env bash
# bdk-test-toolset — core library
# Sourced by every PR repro: source "$BDK_TOOLSET_DIR/lib.sh"
#
# Provides: nigiri lifecycle, bdk-cli build/run, wallet ops,
#           state management, assertions, and utilities.

set -euo pipefail

# ─────────────────────────────────────────────────────────
# Bootstrap: resolve toolset directory and load config
# ─────────────────────────────────────────────────────────

if [[ -z "${BDK_TOOLSET_DIR:-}" ]]; then
    # Try to detect from BASH_SOURCE if sourced directly
    if [[ -n "${BASH_SOURCE[0]:-}" ]]; then
        BDK_TOOLSET_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    else
        BDK_TOOLSET_DIR="$(cd "$(dirname "$0")" && pwd)"
    fi
fi

# Load global config (can be overridden by env vars or repro.sh)
if [[ -f "$BDK_TOOLSET_DIR/config" ]]; then
    # shellcheck source=config
    source "$BDK_TOOLSET_DIR/config"
fi

# ─────────────────────────────────────────────────────────
# Debug mode
# ─────────────────────────────────────────────────────────

if [[ "${BDK_TEST_DEBUG:-0}" == "1" ]]; then
    set -x
fi

# ─────────────────────────────────────────────────────────
# Internal: regtest backend detection (non-fatal)
# ─────────────────────────────────────────────────────────

_BACKEND=""
# shellcheck disable=SC2034
_BACKEND_STRATEGY=""
_NIGIRI_STRATEGY=""
_BITCOIND_BIN=""
_BITCOIN_CLI_BIN=""
_BITCOIND_BIN_SOURCE=""
_BACKEND_CACHE_KEY=""

_resolve_bitcoind_bins() {
    local cache_bin_dir="${BDK_TEST_CACHE_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/bdk-test-toolset}/bitcoin/bin"
    local daemon=""
    local cli=""
    local source_kind="binary"

    if [[ -n "${BITCOIND_BIN:-}" ]]; then
        [[ -x "$BITCOIND_BIN" ]] || return 1
        daemon="$BITCOIND_BIN"
    elif command -v bitcoind &>/dev/null; then
        daemon="$(command -v bitcoind)"
    elif [[ -x "${cache_bin_dir}/bitcoind" ]]; then
        daemon="${cache_bin_dir}/bitcoind"
        source_kind="cached"
    else
        return 1
    fi

    if [[ -n "${BITCOIN_CLI_BIN:-}" ]]; then
        [[ -x "$BITCOIN_CLI_BIN" ]] || return 1
        cli="$BITCOIN_CLI_BIN"
    elif command -v bitcoin-cli &>/dev/null; then
        cli="$(command -v bitcoin-cli)"
    elif [[ -x "${cache_bin_dir}/bitcoin-cli" ]]; then
        cli="${cache_bin_dir}/bitcoin-cli"
        source_kind="cached"
    else
        return 1
    fi

    _BITCOIND_BIN="$daemon"
    _BITCOIN_CLI_BIN="$cli"
    _BITCOIND_BIN_SOURCE="$source_kind"
    return 0
}

_backend_detect() {
    local requested="${BDK_TEST_BACKEND:-auto}"
    local cache_key="${requested}|${PATH:-}|${NIGIRI_DIR:-}|${BITCOIND_BIN:-}|${BITCOIN_CLI_BIN:-}|${BDK_TEST_CACHE_DIR:-}"
    if [[ -n "$_BACKEND" && "$_BACKEND_CACHE_KEY" == "$cache_key" ]]; then
        return 0
    fi

    _BACKEND="unavailable"
    _BACKEND_STRATEGY="unavailable"
    _NIGIRI_STRATEGY="unavailable"
    _BITCOIND_BIN=""
    _BITCOIN_CLI_BIN=""
    _BITCOIND_BIN_SOURCE=""

    local nigiri_strat="unavailable"
    if command -v nigiri &>/dev/null; then
        nigiri_strat="cli"
    elif command -v docker &>/dev/null && [[ -n "${NIGIRI_DIR:-}" && -f "$NIGIRI_DIR/docker-compose.yml" ]]; then
        nigiri_strat="compose"
    elif command -v docker &>/dev/null; then
        nigiri_strat="docker"
    fi

    case "$requested" in
        bitcoind)
            if _resolve_bitcoind_bins; then
                _BACKEND="bitcoind"
                _BACKEND_STRATEGY="$_BITCOIND_BIN_SOURCE"
                _NIGIRI_STRATEGY="bitcoind"
            fi
            ;;
        nigiri)
            if [[ "$nigiri_strat" != "unavailable" ]]; then
                _BACKEND="nigiri"
                _BACKEND_STRATEGY="$nigiri_strat"
                _NIGIRI_STRATEGY="$nigiri_strat"
            fi
            ;;
        auto)
            if [[ "$nigiri_strat" == "cli" || "$nigiri_strat" == "compose" ]]; then
                _BACKEND="nigiri"
                _BACKEND_STRATEGY="$nigiri_strat"
                _NIGIRI_STRATEGY="$nigiri_strat"
            elif _resolve_bitcoind_bins; then
                _BACKEND="bitcoind"
                _BACKEND_STRATEGY="$_BITCOIND_BIN_SOURCE"
                _NIGIRI_STRATEGY="bitcoind"
            elif [[ "$nigiri_strat" == "docker" ]]; then
                _BACKEND="nigiri"
                _BACKEND_STRATEGY="docker"
                _NIGIRI_STRATEGY="docker"
            fi
            ;;
        *)
            _BACKEND="unavailable"
            _BACKEND_STRATEGY="invalid"
            _NIGIRI_STRATEGY="unavailable"
            ;;
    esac

    _BACKEND_CACHE_KEY="$cache_key"
    return 0
}

_backend_require() {
    _backend_detect
    if [[ "$_BACKEND_STRATEGY" == "invalid" ]]; then
        fail "Unknown BDK_TEST_BACKEND='${BDK_TEST_BACKEND:-}'. Use 'auto', 'bitcoind', or 'nigiri'."
    fi
    if [[ "$_BACKEND" == "unavailable" ]]; then
        fail "No regtest backend available (BDK_TEST_BACKEND=${BDK_TEST_BACKEND:-auto}). Install bitcoind+bitcoin-cli (or run bitcoind_download), nigiri CLI, or Docker."
    fi
}

_nigiri_detect_strategy() {
    _backend_detect
}

# ─────────────────────────────────────────────────────────
# Colors and output
# ─────────────────────────────────────────────────────────

if [[ -n "${NO_COLOR:-}" || "${BDK_TEST_PLAIN:-0}" == "1" ]]; then
    _COLOR_RESET=''
    _COLOR_GREEN=''
    _COLOR_YELLOW=''
    _COLOR_RED=''
    _COLOR_BLUE=''
    _COLOR_CYAN=''
    # shellcheck disable=SC2034
    _COLOR_BOLD=''
else
    _COLOR_RESET='\033[0m'
    _COLOR_GREEN='\033[0;32m'
    _COLOR_YELLOW='\033[1;33m'
    _COLOR_RED='\033[0;31m'
    _COLOR_BLUE='\033[0;34m'
    _COLOR_CYAN='\033[0;36m'
    # shellcheck disable=SC2034
    _COLOR_BOLD='\033[1m'
fi

_color() { printf "%b" "$1"; }
_reset() { printf "%b" "$_COLOR_RESET"; }

log()    { printf "%b[INFO]%b %s\n" "$_COLOR_GREEN" "$_COLOR_RESET" "$*"; }
warn()   { printf "%b[WARN]%b %s\n" "$_COLOR_YELLOW" "$_COLOR_RESET" "$*" >&2; }
fail()   { printf "%b[FAIL]%b %s\n" "$_COLOR_RED" "$_COLOR_RESET" "$*" >&2; exit 1; }
info()   { printf "%b      %b%s\n" "$_COLOR_BLUE" "$_COLOR_RESET" "$*"; }

step() {
    printf "\n%b━━━ %s ━━━%b\n" "$_COLOR_CYAN" "$*" "$_COLOR_RESET"
}

done_test() {
    printf "\n%b════════════════════════════════════════%b\n" "$_COLOR_GREEN" "$_COLOR_RESET"
    printf "%b  %s%b\n" "$_COLOR_GREEN" "$*" "$_COLOR_RESET"
    printf "%b════════════════════════════════════════%b\n\n" "$_COLOR_GREEN" "$_COLOR_RESET"
}

# ─────────────────────────────────────────────────────────
# Utility functions
# ─────────────────────────────────────────────────────────

require_command() {
    if ! command -v "$1" &>/dev/null; then
        fail "Required command not found: $1"
    fi
}

_is_git_repo() {
    local path="$1"
    [[ -d "$path" && ( -d "$path/.git" || -f "$path/.git" ) ]] || return 1
    if command -v git &>/dev/null; then
        git -C "$path" rev-parse --is-inside-work-tree &>/dev/null
        return $?
    fi
    return 0
}

_num_gt() {
    local a="$1"
    local b="$2"
    if [[ "$a" =~ ^-?[0-9]+$ && "$b" =~ ^-?[0-9]+$ ]]; then
        local a_sign="" b_sign=""
        [[ "$a" == -* ]] && { a_sign="-"; a="${a#-}"; }
        [[ "$b" == -* ]] && { b_sign="-"; b="${b#-}"; }
        local a_val=$(( ${a_sign}10#${a} ))
        local b_val=$(( ${b_sign}10#${b} ))
        (( a_val > b_val ))
        return $?
    fi
    if [[ ! "$a" =~ ^-?([0-9]+(\.[0-9]*)?|\.[0-9]+)$ || ! "$b" =~ ^-?([0-9]+(\.[0-9]*)?|\.[0-9]+)$ ]]; then
        fail "Numeric comparison requires valid numbers (got '${a}' and '${b}')"
    fi
    awk -v a="$a" -v b="$b" 'BEGIN { exit !(a + 0 > b + 0) }'
}

btc_to_sats() {
    # Usage: btc_to_sats 1.5  -> 150000000
    local input="${1:?btc amount is required}"
    local sign=""
    case "$input" in
        -*) sign="-"; input="${input#-}" ;;
        +*) input="${input#+}" ;;
    esac

    if [[ ! "$input" =~ ^([0-9]+(\.[0-9]*)?|\.[0-9]+)$ ]]; then
        fail "Invalid BTC amount: $1"
    fi

    local whole="${input%%.*}"
    local frac=""
    if [[ "$input" == *.* ]]; then
        frac="${input#*.}"
    fi
    whole="${whole:-0}"

    local round_digit="${frac:8:1}"
    frac="${frac:0:8}"
    while [[ ${#frac} -lt 8 ]]; do
        frac="${frac}0"
    done

    local sats=$(( 10#${whole} * 100000000 + 10#${frac} ))
    if [[ -n "$round_digit" && "$round_digit" -ge 5 ]]; then
        sats=$(( sats + 1 ))
    fi

    if [[ "$sats" -eq 0 ]]; then
        printf "0"
    else
        printf "%s%d" "$sign" "$sats"
    fi
}

sats_to_btc() {
    # Usage: sats_to_btc 150000000 -> 1.50000000
    local input="${1:?satoshi amount is required}"
    local sign=""
    case "$input" in
        -*) sign="-"; input="${input#-}" ;;
        +*) input="${input#+}" ;;
    esac

    if [[ ! "$input" =~ ^[0-9]+$ ]]; then
        fail "Invalid satoshi amount: $1"
    fi

    local sats=$(( 10#${input} ))
    local whole=$(( sats / 100000000 ))
    local frac=$(( sats % 100000000 ))
    if [[ "$sats" -eq 0 ]]; then
        sign=""
    fi
    printf "%s%d.%08d" "$sign" "$whole" "$frac"
}

_canonical_file_path() {
    local target="${1:?path is required}"
    while [[ -L "$target" ]] && command -v readlink &>/dev/null; do
        local link_dir link_target
        link_dir="$(cd "$(dirname "$target")" && pwd -P)"
        link_target="$(readlink "$target")"
        if [[ "$link_target" == /* ]]; then
            target="$link_target"
        else
            target="${link_dir}/${link_target}"
        fi
    done
    local dir
    dir="$(cd "$(dirname "$target")" && pwd -P)"
    printf "%s/%s" "$dir" "$(basename "$target")"
}

wait_for() {
    # Legacy: wait_for <script_or_cmd> [timeout_secs=30] [interval_secs=0.5]
    # Safe:   wait_for [--timeout N] [--interval N] -- <cmd> [args...]
    local timeout="30"
    local interval="0.5"
    local use_argv=0
    local cmd_str=""
    local -a cmd_argv=()

    if [[ "${1:-}" == "--timeout" || "${1:-}" == "--interval" || "${1:-}" == "--" ]]; then
        while [[ $# -gt 0 ]]; do
            case "$1" in
                --timeout)
                    timeout="${2:?--timeout requires a value}"
                    shift 2
                    ;;
                --interval)
                    interval="${2:?--interval requires a value}"
                    shift 2
                    ;;
                --)
                    shift
                    use_argv=1
                    cmd_argv=("$@")
                    break
                    ;;
                *)
                    fail "wait_for: unknown option '$1' (expected --timeout, --interval, or --)"
                    ;;
            esac
        done
        if (( use_argv == 0 || ${#cmd_argv[@]} == 0 )); then
            fail "wait_for: command required after --"
        fi
    else
        cmd_str="${1:?}"
        timeout="${2:-30}"
        interval="${3:-0.5}"
    fi

    local elapsed="0"
    while true; do
        if (( use_argv == 1 )); then
            if "${cmd_argv[@]}" &>/dev/null; then
                return 0
            fi
        else
            if eval "$cmd_str" &>/dev/null; then
                return 0
            fi
        fi

        sleep "$interval"
        elapsed="$(awk -v e="$elapsed" -v i="$interval" 'BEGIN { printf "%.6f", e + i }')"
        if awk -v e="$elapsed" -v t="$timeout" 'BEGIN { exit !(e > t) }'; then
            if (( use_argv == 1 )); then
                fail "Timeout after ${timeout}s waiting for: ${cmd_argv[*]}"
            else
                fail "Timeout after ${timeout}s waiting for: $cmd_str"
            fi
        fi
    done
}

# Resolve a crates.io dependency to an exact local checkout.
#
# Usage:
#   cargo_path_dependency_prepare <consumer-manifest> <package-name> <checkout-path>
#
# Exports:
#   CARGO_PATH_DEPENDENCY_NAME
#   CARGO_PATH_DEPENDENCY_PATH
#   CARGO_PATH_DEPENDENCY_MANIFEST
#   CARGO_PATH_DEPENDENCY_VERSION
#   CARGO_PATH_DEPENDENCY_COMMIT
#   CARGO_PATH_DEPENDENCY_PATCH_CONFIG
cargo_path_dependency_prepare() {
    local consumer_manifest="${1:?consumer manifest is required}"
    local package_name="${2:?package name is required}"
    local checkout_path="${3:?checkout path is required}"

    require_command cargo
    require_command jq

    [[ -f "$consumer_manifest" ]] || fail "Consumer manifest not found: $consumer_manifest"
    [[ -d "$checkout_path" ]] || fail "Dependency checkout not found: $checkout_path"

    checkout_path="$(cd "$checkout_path" && pwd -P)"
    local dependency_manifest="$checkout_path/Cargo.toml"
    [[ -f "$dependency_manifest" ]] || fail "Dependency manifest not found: $dependency_manifest"
    dependency_manifest="$(_canonical_file_path "$dependency_manifest")"

    local dependency_metadata
    dependency_metadata="$(cargo metadata \
        --manifest-path "$dependency_manifest" \
        --no-deps \
        --format-version 1)"

    local dependency_version
    dependency_version="$(jq -r \
        --arg package "$package_name" \
        '[.packages[] | select(.name == $package)][0].version // empty' \
        <<<"$dependency_metadata")"
    [[ -n "$dependency_version" ]] || fail "Package '$package_name' not found in $dependency_manifest"

    local dependency_commit="unknown"
    if command -v git &>/dev/null && git -C "$checkout_path" rev-parse --is-inside-work-tree &>/dev/null; then
        dependency_commit="$(git -C "$checkout_path" rev-parse HEAD)"
    fi

    # Literal single quotes are intentional TOML syntax for cargo --config.
    # shellcheck disable=SC2089
    local patch_config="patch.crates-io.${package_name}.path='$checkout_path'"

    step "Resolve local ${package_name} checkout"
    cargo update \
        --manifest-path "$consumer_manifest" \
        --config "$patch_config" \
        -p "$package_name" \
        --precise "$dependency_version"

    local resolved_metadata
    resolved_metadata="$(cargo metadata \
        --manifest-path "$consumer_manifest" \
        --config "$patch_config" \
        --locked \
        --format-version 1)"

    local resolved_count
    local resolved_manifest
    resolved_count="$(jq -r \
        --arg package "$package_name" \
        '[.packages[] | select(.name == $package)] | length' \
        <<<"$resolved_metadata")"
    resolved_manifest="$(jq -r \
        --arg package "$package_name" \
        '[.packages[] | select(.name == $package)][0].manifest_path // empty' \
        <<<"$resolved_metadata")"

    if [[ -n "$resolved_manifest" && -e "$resolved_manifest" ]]; then
        resolved_manifest="$(_canonical_file_path "$resolved_manifest")"
    fi

    assert_eq "$resolved_count" "1" "Exactly one $package_name package must be resolved"
    assert_eq "$resolved_manifest" "$dependency_manifest" "Cargo must resolve the selected checkout"

    CARGO_PATH_DEPENDENCY_NAME="$package_name"
    CARGO_PATH_DEPENDENCY_PATH="$checkout_path"
    CARGO_PATH_DEPENDENCY_MANIFEST="$dependency_manifest"
    CARGO_PATH_DEPENDENCY_VERSION="$dependency_version"
    CARGO_PATH_DEPENDENCY_COMMIT="$dependency_commit"
    CARGO_PATH_DEPENDENCY_PATCH_CONFIG="$patch_config"

    export CARGO_PATH_DEPENDENCY_NAME
    export CARGO_PATH_DEPENDENCY_PATH
    export CARGO_PATH_DEPENDENCY_MANIFEST
    export CARGO_PATH_DEPENDENCY_VERSION
    export CARGO_PATH_DEPENDENCY_COMMIT
    # shellcheck disable=SC2090
    export CARGO_PATH_DEPENDENCY_PATCH_CONFIG

    info "Testing ${package_name} v${dependency_version}"
    info "Commit: ${dependency_commit}"
    info "Manifest: ${dependency_manifest}"
}

# ─────────────────────────────────────────────────────────
# State management
# ─────────────────────────────────────────────────────────

STATE_FILE="${STATE_FILE:-$PWD/state.env}"

_shell_single_quote() {
    local s="$1"
    local out="'"
    while [[ "$s" == *"'"* ]]; do
        out="${out}${s%%\'*}'\\''"
        s="${s#*\'}"
    done
    out="${out}${s}'"
    printf "%s" "$out"
}

save_state() {
    local key="$1"
    local value="$2"
    local quoted_value
    quoted_value="$(_shell_single_quote "$value")"
    local new_line="export ${key}=${quoted_value}"

    local state_dir
    state_dir="$(dirname "$STATE_FILE")"
    mkdir -p "$state_dir"

    local tmp_file
    tmp_file="$(mktemp "${state_dir}/.state.XXXXXX")"

    local replaced=0
    if [[ -f "$STATE_FILE" ]]; then
        local line
        while IFS= read -r line || [[ -n "$line" ]]; do
            if [[ "$line" == "export ${key}="* ]]; then
                if (( replaced == 0 )); then
                    printf "%s\n" "$new_line" >> "$tmp_file"
                    replaced=1
                fi
            else
                printf "%s\n" "$line" >> "$tmp_file"
            fi
        done < "$STATE_FILE"
    fi

    if (( replaced == 0 )); then
        printf "%s\n" "$new_line" >> "$tmp_file"
    fi

    mv "$tmp_file" "$STATE_FILE"
}

load_state() {
    local key="$1"
    if [[ -f "$STATE_FILE" ]]; then
        # shellcheck disable=SC1090
        source "$STATE_FILE"
        printf "%s" "${!key:-}"
    fi
}

require_state() {
    local key="$1"
    local msg="${2:-}"
    if [[ -z "$msg" ]]; then
        msg="$(printf "Required state variable '%s' is not set. Run the previous step first." "$key")"
    fi
    local val
    val="$(load_state "$key")"
    if [[ -z "$val" ]]; then
        fail "$msg"
    fi
    printf "%s" "$val"
}

# ─────────────────────────────────────────────────────────
# Assertions
# ─────────────────────────────────────────────────────────

assert_eq() {
    local actual="$1"
    local expected="$2"
    local msg="${3:-}"
    if [[ "$actual" != "$expected" ]]; then
        fail "${msg:+$msg: }expected '${expected}', got '${actual}'"
    fi
    log "  ✓ assert_eq: $(printf '%s' "$actual" | head -c 80)"
}

assert_gt() {
    local actual="$1"
    local threshold="$2"
    local msg="${3:-}"
    if ! _num_gt "$actual" "$threshold"; then
        fail "${msg:+$msg: }expected > ${threshold}, got ${actual}"
    fi
    log "  ✓ assert_gt: ${actual} > ${threshold}"
}

assert_contains() {
    local haystack="$1"
    local needle="$2"
    local msg="${3:-}"
    if [[ "$haystack" != *"$needle"* ]]; then
        fail "${msg:+$msg: }expected output to contain '${needle}'"
    fi
    log "  ✓ assert_contains: found '${needle}'"
}

assert_mempool_has() {
    local txid="$1"
    if ! nigiri_rpc getmempoolentry "$txid" &>/dev/null; then
        fail "Expected tx ${txid} to be in mempool, but it was not found"
    fi
    log "  ✓ assert_mempool_has: ${txid:0:16}..."
}

assert_mempool_missing() {
    local txid="$1"
    if nigiri_rpc getmempoolentry "$txid" &>/dev/null; then
        fail "Expected tx ${txid} to NOT be in mempool, but it is still present"
    fi
    log "  ✓ assert_mempool_missing: ${txid:0:16}..."
}

# ─────────────────────────────────────────────────────────
# Nigiri / Managed bitcoind / Regtest Infrastructure
# ─────────────────────────────────────────────────────────

_bitcoind_datadir() {
    printf "%s" "${BITCOIND_DATADIR:-$PWD/.data/bitcoind}"
}

_bitcoind_wallet_rpc() {
    local wallet="${BITCOIND_MINER_WALLET:-bdk_test_miner}"
    nigiri_rpc "-rpcwallet=${wallet}" "$@"
}

_bitcoind_ensure_miner_wallet() {
    local wallet="${BITCOIND_MINER_WALLET:-bdk_test_miner}"
    local loaded_wallets
    loaded_wallets="$(nigiri_rpc listwallets 2>/dev/null || echo '[]')"
    if [[ "$loaded_wallets" == *"\"${wallet}\""* ]]; then
        return 0
    fi

    if nigiri_rpc loadwallet "$wallet" >/dev/null 2>&1; then
        return 0
    fi

    nigiri_rpc createwallet "$wallet" >/dev/null || {
        fail "Failed to create or load bitcoind miner wallet '${wallet}'"
    }
}

bitcoind_download() {
    local version="${1:-28.1}"
    local cache_dir="${BDK_TEST_CACHE_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/bdk-test-toolset}"
    local bin_dir="${cache_dir}/bitcoin/bin"

    if [[ -x "${bin_dir}/bitcoind" && -x "${bin_dir}/bitcoin-cli" ]]; then
        local existing_ver
        existing_ver="$("${bin_dir}/bitcoind" --version 2>/dev/null || true)"
        if [[ "$existing_ver" == *"v${version}"* ]]; then
            log "bitcoind v${version} already cached in ${bin_dir}"
            return 0
        fi
    fi

    require_command curl
    require_command tar

    local os arch triple
    os="$(uname -s)"
    arch="$(uname -m)"
    case "${os}:${arch}" in
        Linux:x86_64)                triple="x86_64-linux-gnu" ;;
        Linux:aarch64|Linux:arm64)   triple="aarch64-linux-gnu" ;;
        Darwin:arm64|Darwin:aarch64) triple="arm64-apple-darwin" ;;
        Darwin:x86_64)               triple="x86_64-apple-darwin" ;;
        *)
            fail "Unsupported platform for bitcoind_download: ${os}/${arch}"
            ;;
    esac

    local tarball="bitcoin-${version}-${triple}.tar.gz"
    local base_url="https://bitcoincore.org/bin/bitcoin-core-${version}"

    local tmp_dir
    tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/bdk-bitcoind-dl.XXXXXX")"

    step "Downloading Bitcoin Core v${version} (${triple})"
    if ! (
        _dl_tmp_dir="$tmp_dir"
        trap 'rm -rf "${_dl_tmp_dir:?}"' EXIT

        log "Fetching SHA256SUMS..."
        curl -fsSL "${base_url}/SHA256SUMS" -o "${_dl_tmp_dir}/SHA256SUMS" || {
            fail "Failed to download ${base_url}/SHA256SUMS"
        }

        local expected_sha
        expected_sha="$(awk -v f="$tarball" '$2 == f || $2 == "*" f { print $1; exit }' "${_dl_tmp_dir}/SHA256SUMS")"
        if [[ -z "$expected_sha" ]]; then
            fail "Tarball '${tarball}' not found in SHA256SUMS for Bitcoin Core v${version}"
        fi

        log "Fetching ${tarball}..."
        curl -fsSL "${base_url}/${tarball}" -o "${_dl_tmp_dir}/${tarball}" || {
            fail "Failed to download ${base_url}/${tarball}"
        }

        local actual_sha=""
        if command -v sha256sum &>/dev/null; then
            actual_sha="$(sha256sum "${_dl_tmp_dir}/${tarball}" | awk '{ print $1 }')"
        elif command -v shasum &>/dev/null; then
            actual_sha="$(shasum -a 256 "${_dl_tmp_dir}/${tarball}" | awk '{ print $1 }')"
        else
            fail "Neither sha256sum nor shasum found; cannot verify SHA256SUMS"
        fi

        if [[ "$actual_sha" != "$expected_sha" ]]; then
            fail "SHA256 mismatch for ${tarball}: expected ${expected_sha}, got ${actual_sha}"
        fi
        log "SHA256 verified: ${actual_sha}"

        tar -xzf "${_dl_tmp_dir}/${tarball}" -C "${_dl_tmp_dir}" \
            "bitcoin-${version}/bin/bitcoind" \
            "bitcoin-${version}/bin/bitcoin-cli" || {
            fail "Failed to extract bitcoind and bitcoin-cli from ${tarball}"
        }

        mkdir -p "$bin_dir"
        cp "${_dl_tmp_dir}/bitcoin-${version}/bin/bitcoind" "${bin_dir}/bitcoind"
        cp "${_dl_tmp_dir}/bitcoin-${version}/bin/bitcoin-cli" "${bin_dir}/bitcoin-cli"
        chmod +x "${bin_dir}/bitcoind" "${bin_dir}/bitcoin-cli"
    ); then
        fail "bitcoind_download failed for v${version}"
    fi

    _BACKEND_CACHE_KEY=""
    log "Installed bitcoind and bitcoin-cli v${version} to ${bin_dir}"
}

nigiri_up() {
    _backend_require
    local services="${1:-bitcoin electrs electrum-ws chopsticks}"

    if [[ "$_BACKEND" == "bitcoind" ]]; then
        step "Starting regtest bitcoind"

        local datadir
        datadir="$(_bitcoind_datadir)"
        mkdir -p "$datadir"

        if nigiri_rpc getblockchaininfo &>/dev/null; then
            log "bitcoind already running on RPC port ${RPC_PORT}"
        else
            local -a bitcoind_args=(
                -regtest
                -daemon
                "-datadir=${datadir}"
                -server=1
                -txindex=1
                -fallbackfee=0.0002
                "-rpcuser=${RPC_USER}"
                "-rpcpassword=${RPC_PASS}"
                "-rpcport=${RPC_PORT}"
                "-port=${BITCOIND_P2P_PORT:-18444}"
            )

            # Bitcoin Core v32+ removed -mempoolfullrbf (full-RBF is always enabled).
            local help_out
            help_out="$("$_BITCOIND_BIN" -help 2>/dev/null || true)"
            if [[ "$help_out" == *"-mempoolfullrbf"* ]]; then
                bitcoind_args+=(-mempoolfullrbf=1)
            fi

            log "Starting bitcoind (${_BACKEND_STRATEGY}: ${_BITCOIND_BIN})..."
            "$_BITCOIND_BIN" "${bitcoind_args[@]}" >/dev/null
        fi

        log "Waiting for bitcoind RPC..."
        wait_for --timeout 30 --interval 0.5 -- nigiri_rpc getblockchaininfo

        local info blocks chain subver
        info="$(nigiri_rpc getblockchaininfo 2>/dev/null || echo '{}')"
        blocks="$(printf "%s" "$info" | jq -r '.blocks // 0')"
        chain="$(printf "%s" "$info" | jq -r '.chain // "?"')"
        subver="$(printf "%s" "$info" | jq -r '.subversion // "?"')"

        if [[ "$chain" != "regtest" ]]; then
            fail "Expected regtest chain, got: ${chain}"
        fi

        _bitcoind_ensure_miner_wallet

        if [[ "$blocks" =~ ^[0-9]+$ ]] && (( blocks < 101 )); then
            local to_mine=$(( 101 - blocks ))
            log "Mining ${to_mine} initial regtest block(s) for coinbase maturity..."
            nigiri_mine "$to_mine"
            blocks="$(nigiri_rpc getblockcount 2>/dev/null || echo "$blocks")"
        fi

        log "Bitcoin Core connected: chain=${chain} blocks=${blocks}"
        info "Subversion: ${subver}"
        return 0
    fi

    step "Starting nigiri services"

    case "$_NIGIRI_STRATEGY" in
        cli)
            if nigiri rpc getblockchaininfo &>/dev/null; then
                log "Nigiri (CLI) already running"
                return 0
            fi
            log "Starting nigiri via CLI..."
            nigiri start --ci
            ;;
        compose)
            local running_svcs
            running_svcs="$(docker compose --project-directory "$NIGIRI_DIR" --file "$NIGIRI_DIR/docker-compose.yml" ps --status running 2>/dev/null || true)"
            if [[ "$running_svcs" == *"bitcoin"* ]]; then
                log "Nigiri (compose) already running"
                return 0
            fi
            log "Starting nigiri via docker compose..."
            local -a service_args=()
            read -ra service_args <<< "$services"
            docker compose --project-directory "$NIGIRI_DIR" --file "$NIGIRI_DIR/docker-compose.yml" up -d "${service_args[@]}"
            ;;
        docker)
            local existing_container
            existing_container="$(_discover_docker_bitcoin_container || true)"
            if [[ -z "$existing_container" ]]; then
                fail "Raw docker mode cannot start services (no docker-compose.yml in '${NIGIRI_DIR:-}' and no running bitcoin container found). Start a container, set NIGIRI_DIR/NIGIRI_BITCOIN_CONTAINER, or use BDK_TEST_BACKEND=bitcoind."
            fi
            log "Using running bitcoin container: ${existing_container}"
            ;;
    esac

    log "Waiting for bitcoind RPC..."
    wait_for --timeout 30 --interval 1 -- nigiri_rpc getblockchaininfo

    local info
    info="$(nigiri_rpc getblockchaininfo 2>/dev/null || echo '{}')"
    local blocks chain subver

    blocks="$(printf "%s" "$info" | jq -r '.blocks // "?"')"
    chain="$(printf "%s" "$info" | jq -r '.chain // "?"')"
    subver="$(printf "%s" "$info" | jq -r '.subversion // "?"')"

    log "Bitcoin Core connected: chain=${chain} blocks=${blocks}"
    info "Subversion: ${subver}"

    # Verify regtest
    if [[ "$chain" != "regtest" ]]; then
        fail "Expected regtest chain, got: ${chain}"
    fi
}

nigiri_down() {
    _backend_detect
    local purge="${1:-}"

    if [[ "$_BACKEND" == "unavailable" ]]; then
        warn "No regtest backend available; nothing to stop"
        return 0
    fi

    if [[ "$_BACKEND" == "bitcoind" ]]; then
        step "Stopping regtest bitcoind"

        local datadir
        datadir="$(_bitcoind_datadir)"
        local pid_file="${datadir}/regtest/bitcoind.pid"
        local daemon_pid=""
        if [[ -f "$pid_file" ]]; then
            daemon_pid="$(cat "$pid_file" 2>/dev/null || true)"
        fi

        if nigiri_rpc getblockchaininfo &>/dev/null; then
            log "Stopping bitcoind..."
            nigiri_rpc stop >/dev/null 2>&1 || true
            local waited=0
            while (( waited < 40 )); do
                if [[ -n "$daemon_pid" ]]; then
                    if ! kill -0 "$daemon_pid" 2>/dev/null; then
                        break
                    fi
                elif ! nigiri_rpc getblockchaininfo &>/dev/null; then
                    break
                fi
                sleep 0.25
                waited=$(( waited + 1 ))
            done
        else
            log "bitcoind is not running"
        fi

        if [[ "$purge" == "--purge" && -n "$datadir" && -d "$datadir" ]]; then
            log "Purging bitcoind datadir: ${datadir}"
            rm -rf "${datadir:?}"
        fi

        log "bitcoind stopped"
        return 0
    fi

    step "Stopping nigiri services"

    case "$_NIGIRI_STRATEGY" in
        cli)
            if [[ "$purge" == "--purge" ]]; then
                nigiri stop --delete
            else
                nigiri stop
            fi
            ;;
        compose)
            docker compose --project-directory "$NIGIRI_DIR" --file "$NIGIRI_DIR/docker-compose.yml" stop bitcoin electrs electrum-ws chopsticks
            if [[ "$purge" == "--purge" ]]; then
                docker compose --project-directory "$NIGIRI_DIR" --file "$NIGIRI_DIR/docker-compose.yml" down -v
            fi
            ;;
        docker)
            warn "Raw docker mode — stop containers manually"
            ;;
    esac

    log "Nigiri services stopped"
}

nigiri_rpc() {
    local method="${1:?RPC method is required}"
    shift

    _backend_detect
    if [[ "$_BACKEND" == "unavailable" ]]; then
        warn "No regtest backend available for RPC: ${method}"
        return 1
    fi

    local result
    if [[ "$_BACKEND" == "bitcoind" ]]; then
        if ! result="$("$_BITCOIN_CLI_BIN" -regtest -rpcconnect=127.0.0.1 -rpcport="$RPC_PORT" -rpcuser="$RPC_USER" -rpcpassword="$RPC_PASS" "$method" "$@" 2>/dev/null)"; then
            return 1
        fi
        printf "%s" "$result"
        return 0
    fi

    case "$_NIGIRI_STRATEGY" in
        cli)
            if ! result="$(nigiri rpc "$method" "$@" 2>/dev/null)"; then
                return 1
            fi
            ;;
        compose)
            if ! result="$(docker compose --project-directory "$NIGIRI_DIR" --file "$NIGIRI_DIR/docker-compose.yml" exec -T bitcoin bitcoin-cli -regtest -rpcuser="$RPC_USER" -rpcpassword="$RPC_PASS" -rpcport="$RPC_PORT" "$method" "$@" 2>/dev/null)"; then
                return 1
            fi
            ;;
        docker)
            local container="${NIGIRI_BITCOIN_CONTAINER:-}"
            if [[ -z "$container" ]]; then
                local containers
                containers="$(docker ps --filter "name=bitcoin" --format '{{.Names}}' 2>/dev/null || true)"
                container="${containers%%$'\n'*}"
            fi
            if [[ -z "$container" ]]; then
                return 1
            fi
            if ! result="$(docker exec "$container" bitcoin-cli -regtest -rpcuser="$RPC_USER" -rpcpassword="$RPC_PASS" -rpcport="$RPC_PORT" "$method" "$@" 2>/dev/null)"; then
                return 1
            fi
            ;;
        *)
            return 1
            ;;
    esac

    # Strip ANSI color codes that nigiri CLI emits
    printf "%s" "$result" | sed $'s/\033\\[[0-9;]*m//g'
}

nigiri_faucet() {
    local address="${1:?address is required}"
    local amount_btc="${2:-1}"

    _backend_require
    log "Funding ${address:0:16}... with ${amount_btc} BTC"

    if [[ "$_BACKEND" == "bitcoind" ]]; then
        _bitcoind_ensure_miner_wallet
        local txid
        txid="$(_bitcoind_wallet_rpc sendtoaddress "$address" "$amount_btc")" || {
            fail "bitcoind faucet sendtoaddress failed for ${address}"
        }
        local miner_addr
        miner_addr="$(_bitcoind_wallet_rpc getnewaddress)" || {
            fail "Failed to generate miner address for confirmation block"
        }
        nigiri_rpc generatetoaddress 1 "$miner_addr" >/dev/null || {
            fail "Failed to mine confirmation block after faucet send"
        }
        log "Faucet txid: ${txid}"
        return 0
    fi

    local faucet_url="http://127.0.0.1:3000/faucet"
    local payload
    payload="{\"address\":\"${address}\",\"amount\":${amount_btc}}"

    local response=""
    if command -v curl &>/dev/null; then
        response="$(curl -sf -X POST "$faucet_url" -H "Content-Type: application/json" -d "$payload" 2>/dev/null || true)"
    fi

    if [[ -n "$response" ]]; then
        log "Faucet response: ${response}"
        return 0
    fi

    warn "Chopsticks faucet unreachable; falling back to RPC sendtoaddress + mine"
    local txid
    txid="$(nigiri_rpc sendtoaddress "$address" "$amount_btc" 2>/dev/null || true)"
    if [[ -z "$txid" ]]; then
        fail "Faucet request failed: chopsticks unreachable and RPC sendtoaddress failed"
    fi
    nigiri_mine 1
    log "Faucet txid (RPC fallback): ${txid}"
}

nigiri_mine() {
    local blocks="${1:-1}"

    _backend_require
    log "Mining ${blocks} block(s)..."

    if [[ "$_BACKEND" == "bitcoind" ]]; then
        _bitcoind_ensure_miner_wallet
        local addr
        addr="$(_bitcoind_wallet_rpc getnewaddress)" || {
            fail "Failed to get miner address from wallet '${BITCOIND_MINER_WALLET:-bdk_test_miner}'"
        }
        nigiri_rpc generatetoaddress "$blocks" "$addr" >/dev/null || {
            fail "Failed to mine ${blocks} block(s) via generatetoaddress"
        }
        return 0
    fi

    local addr=""
    addr="$(nigiri_rpc getnewaddress 2>/dev/null || true)"
    if [[ -n "$addr" ]]; then
        nigiri_rpc generatetoaddress "$blocks" "$addr" >/dev/null || {
            fail "Failed to mine ${blocks} block(s) via generatetoaddress"
        }
    else
        nigiri_rpc -generate "$blocks" >/dev/null || {
            fail "Failed to mine ${blocks} block(s): getnewaddress and -generate both failed"
        }
    fi
}

nigiri_get_balance() {
    local address="$1"
    local minconf="${2:-1}"

    _backend_detect
    if [[ "$_BACKEND" == "bitcoind" ]]; then
        _bitcoind_wallet_rpc getreceivedbyaddress "$address" "$minconf" 2>/dev/null || echo "0"
    else
        nigiri_rpc getreceivedbyaddress "$address" "$minconf" 2>/dev/null || echo "0"
    fi
}

# Backend-agnostic aliases
regtest_up()     { nigiri_up "$@"; }
regtest_down()   { nigiri_down "$@"; }
regtest_rpc()    { nigiri_rpc "$@"; }
regtest_faucet() { nigiri_faucet "$@"; }
regtest_mine()   { nigiri_mine "$@"; }

# ─────────────────────────────────────────────────────────
# bdk-cli management
# ─────────────────────────────────────────────────────────

BDK_DATADIR="${BDK_DATADIR:-$PWD/.data/bdk}"

_bdk_cli_check_version() {
    if [[ -z "${BDK_BIN:-}" || ! -x "${BDK_BIN:-}" ]]; then
        fail "BDK_BIN is not set or not executable: ${BDK_BIN:-<empty>}"
    fi

    local ver_output
    ver_output="$("$BDK_BIN" --version 2>&1 || true)"
    if [[ ! "$ver_output" =~ ([0-9]+)\.([0-9]+)\.([0-9]+) ]]; then
        fail "Unable to determine bdk-cli version from '${BDK_BIN} --version' (output: ${ver_output})"
    fi

    local major="${BASH_REMATCH[1]}"
    local version="${BASH_REMATCH[1]}.${BASH_REMATCH[2]}.${BASH_REMATCH[3]}"
    if (( 10#${major} < 3 )); then
        fail "Unsupported bdk-cli version ${version}: bdk-cli >= 3.0.0 is required for 'wallet config' and '--ext-descriptor'/'--int-descriptor'"
    fi
}

bdk_cli_ensure() {
    local mode="${BDK_CLI_MODE:-source}"

    # Check if already available
    if [[ -n "${BDK_BIN:-}" ]] && [[ -x "$BDK_BIN" ]]; then
        log "bdk-cli binary found: ${BDK_BIN}"
        _bdk_cli_check_version
        return 0
    fi

    if command -v bdk-cli &>/dev/null && [[ "$mode" != "source" ]]; then
        BDK_BIN="$(command -v bdk-cli)"
        log "bdk-cli found in PATH: ${BDK_BIN}"
        _bdk_cli_check_version
        return 0
    fi

    # shellcheck disable=SC2119
    case "$mode" in
        source) bdk_cli_build_source ;;
        release) bdk_cli_install_release "${BDK_CLI_VERSION:-}" ;;
        binary)
            if [[ -z "${BDK_BIN:-}" || ! -x "${BDK_BIN:-}" ]]; then
                fail "BDK_CLI_MODE=binary requires BDK_BIN to point to an executable binary"
            fi
            ;;
        *)
            fail "Unknown BDK_CLI_MODE: ${mode}. Use 'source', 'release', or 'binary'."
            ;;
    esac

    _bdk_cli_check_version
}

# shellcheck disable=SC2120
bdk_cli_build_source() {
    local patch_file=""
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --patch)
                if [[ $# -lt 2 || -z "${2:-}" ]]; then
                    fail "--patch requires a patch file path"
                fi
                patch_file="$2"
                shift 2
                ;;
            *)
                fail "Unknown option for bdk_cli_build_source: $1"
                ;;
        esac
    done

    local wallet_repo="${BDK_WALLET_REPO:-$BDK_TOOLSET_DIR/../../bdk_wallet}"
    local cli_repo="${BDK_CLI_REPO:-$BDK_TOOLSET_DIR/../../bdk-cli}"

    # Validate repos exist (supports standard clones and git worktrees)
    if ! _is_git_repo "$wallet_repo"; then
        fail "bdk_wallet repo not found at: ${wallet_repo}"
    fi
    if ! _is_git_repo "$cli_repo"; then
        fail "bdk-cli repo not found at: ${cli_repo}"
    fi

    step "Building bdk-cli from source"

    log "bdk_wallet : ${wallet_repo}"
    log "bdk-cli    : ${cli_repo}"

    # Apply optional patch in an isolated temporary detached worktree so $cli_repo stays clean
    if [[ -n "$patch_file" ]]; then
        if [[ ! -f "$patch_file" ]]; then
            fail "Patch file not found: ${patch_file}"
        fi
        patch_file="$(_canonical_file_path "$patch_file")"
        local out_bin_dir="$PWD/.data/bin"
        local out_bin="${out_bin_dir}/bdk-cli"
        local tmp_base
        tmp_base="$(mktemp -d "${TMPDIR:-/tmp}/bdk-cli-patch.XXXXXX")"

        if ! (
            _patch_cli_repo="$cli_repo"
            _patch_tmp_base="$tmp_base"
            _patch_tmp_wt="${_patch_tmp_base}/worktree"
            trap 'git -C "$_patch_cli_repo" worktree remove --force "$_patch_tmp_wt" >/dev/null 2>&1 || true; rm -rf "${_patch_tmp_base:?}"' EXIT

            log "Creating isolated worktree for patched build..."
            git -C "$_patch_cli_repo" worktree add --detach "$_patch_tmp_wt" HEAD >/dev/null || {
                fail "Failed to create temporary git worktree for ${cli_repo}"
            }

            log "Applying patch in isolated worktree: ${patch_file}"
            git -C "$_patch_tmp_wt" apply "$patch_file" || {
                fail "Failed to apply patch: ${patch_file}"
            }

            cargo_path_dependency_prepare "${_patch_tmp_wt}/Cargo.toml" bdk_wallet "$wallet_repo"
            log "Building patched bdk-cli (this may take a while)..."
            cargo build \
                --manifest-path "${_patch_tmp_wt}/Cargo.toml" \
                --config "$CARGO_PATH_DEPENDENCY_PATCH_CONFIG" \
                --features rpc || {
                fail "cargo build failed in patched worktree"
            }

            mkdir -p "$out_bin_dir"
            cp "${_patch_tmp_wt}/target/debug/bdk-cli" "$out_bin"
            chmod +x "$out_bin"
        ); then
            fail "Patched bdk-cli build failed"
        fi

        BDK_BIN="$out_bin"
        save_state "BDK_BIN" "$BDK_BIN"
        log "bdk-cli built (patched): ${BDK_BIN}"
        return 0
    fi

    # Resolve and build with a verified [patch.crates-io] override.
    cargo_path_dependency_prepare "$cli_repo/Cargo.toml" bdk_wallet "$wallet_repo"
    log "Building (this may take a while)..."
    cargo build \
        --manifest-path "$cli_repo/Cargo.toml" \
        --config "$CARGO_PATH_DEPENDENCY_PATCH_CONFIG" \
        --features rpc || {
        fail "cargo build failed"
    }

    BDK_BIN="$cli_repo/target/debug/bdk-cli"
    save_state "BDK_BIN" "$BDK_BIN"
    log "bdk-cli built: ${BDK_BIN}"
}

bdk_cli_install_release() {
    local version="${1:-latest}"

    step "Installing bdk-cli from crates.io"

    local version_arg=""
    if [[ "$version" != "latest" ]]; then
        version_arg="--version ${version}"
    fi

    log "Installing bdk-cli ${version}..."
    # shellcheck disable=SC2086
    cargo install bdk-cli --features="rpc,sqlite,compiler" $version_arg || {
        fail "cargo install bdk-cli failed"
    }

    BDK_BIN="$(command -v bdk-cli)"
    save_state "BDK_BIN" "$BDK_BIN"
    log "bdk-cli installed: ${BDK_BIN}"
}

bdk_cli() {
    if [[ -z "${BDK_BIN:-}" ]]; then
        fail "BDK_BIN is not set. Call bdk_cli_ensure first."
    fi
    "$BDK_BIN" --datadir "$BDK_DATADIR" -n regtest "$@"
}

# ─────────────────────────────────────────────────────────
# Wallet operations (via bdk-cli)
# ─────────────────────────────────────────────────────────

_redact_descriptor() {
    local input="$1"
    printf "%s" "$input" | sed -E 's/(xprv|tprv)[A-Za-z0-9]+/[REDACTED]/g'
}

bdk_wallet_init() {
    local wallet_name="${WALLET_NAME:-}"
    if [[ -z "$wallet_name" ]]; then
        fail "WALLET_NAME is required for bdk_wallet_init"
    fi

    # Skip if already initialized
    if [[ -n "$(load_state 'DESCRIPTOR')" ]]; then
        log "Wallet '${wallet_name}' already initialized (DESCRIPTOR found in state)"
        return 0
    fi

    step "Initializing bdk wallet: ${wallet_name}"

    require_command jq

    # Generate keys
    log "Generating keys..."
    local key_output
    key_output="$(bdk_cli key generate 2>/dev/null || true)"
    local xprv
    xprv="$(printf "%s" "$key_output" | jq -r '.xprv // .extended_prv_key // .mnemonic // empty')"

    if [[ -z "$xprv" ]]; then
        fail "Failed to generate keys. Output: $(_redact_descriptor "$key_output")"
    fi
    save_state "XPRV" "$xprv"

    # Derive descriptors (BIP84: wpkh, regtest path m/84h/1h/0h/{0,1})
    log "Deriving descriptors..."
    local derive_output ext_prv
    derive_output="$(bdk_cli key derive --xprv "$xprv" --derivation_path "m/84h/1h/0h" 2>/dev/null || true)"
    ext_prv="$(printf "%s" "$derive_output" | jq -r '.xprv // empty')"
    if [[ -z "$ext_prv" ]]; then
        fail "Failed to derive account key. Output: $(_redact_descriptor "$derive_output")"
    fi
    # bdk-cli 4.x returns keys with a trailing '/*'; strip it before appending /{0,1}/*
    ext_prv="${ext_prv%/\*}"
    local desc
    desc="wpkh(${ext_prv}/0/*)"
    local change_desc
    change_desc="wpkh(${ext_prv}/1/*)"
    save_state "DESCRIPTOR" "$desc"
    save_state "CHANGE_DESCRIPTOR" "$change_desc"
    info "Descriptor: $(_redact_descriptor "$desc")"

    # Configure wallet (bdk-cli >= 3.0.0 uses --ext-descriptor / --int-descriptor)
    log "Configuring wallet..."
    rm -rf "${BDK_DATADIR:?}/${wallet_name:?}"
    bdk_cli wallet --wallet "$wallet_name" config \
        --ext-descriptor "$desc" \
        --int-descriptor "$change_desc" \
        --client-type rpc \
        --database-type sqlite \
        --url "127.0.0.1:${RPC_PORT}" \
        --basic-auth "${RPC_USER}:${RPC_PASS}" \
        --force 2>/dev/null || {
        fail "Failed to configure wallet"
    }

    # Show first address
    local first_addr
    first_addr="$(bdk_cli wallet --wallet "$wallet_name" new_address 2>/dev/null | jq -r '.address')"
    info "First address: ${first_addr}"
    save_state "WALLET_ADDR" "$first_addr"

    log "Wallet '${wallet_name}' initialized"
}

bdk_wallet_fund() {
    local amount_btc="${1:-1}"
    local wallet_name="${WALLET_NAME:-}"

    if [[ -z "$wallet_name" ]]; then
        fail "WALLET_NAME is required for bdk_wallet_fund"
    fi

    step "Funding wallet: ${wallet_name}"

    local addr
    addr="$(bdk_cli wallet --wallet "$wallet_name" new_address 2>/dev/null | jq -r '.address')"

    if [[ -z "$addr" || "$addr" == "null" ]]; then
        fail "Failed to get new address"
    fi

    log "Address: ${addr}"

    nigiri_faucet "$addr" "$amount_btc"

    log "Running full scan..."
    bdk_cli wallet --wallet "$wallet_name" full_scan >/dev/null 2>&1 || {
        warn "full_scan had issues, trying sync instead"
        bdk_cli wallet --wallet "$wallet_name" sync >/dev/null 2>&1 || true
    }

    local balance
    balance="$(bdk_cli wallet --wallet "$wallet_name" balance 2>/dev/null | jq -r '.confirmed // "0"')"
    log "Confirmed balance: ${balance} sats"

    local min_sats
    min_sats="$(btc_to_sats "$amount_btc")"
    assert_gt "$balance" "$((min_sats - 100000))" "Balance should be at least ~${amount_btc} BTC"
}

bdk_wallet_sync() {
    local wallet_name="${WALLET_NAME:-}"

    if [[ -z "$wallet_name" ]]; then
        fail "WALLET_NAME is required for bdk_wallet_sync"
    fi

    step "Syncing wallet: ${wallet_name}"

    bdk_cli wallet --wallet "$wallet_name" sync >/dev/null 2>&1 || true

    local balance
    balance="$(bdk_cli wallet --wallet "$wallet_name" balance 2>/dev/null || echo '{}')"
    local confirmed pending untrusted_pending

    confirmed="$(echo "$balance" | jq -r '.confirmed // "0"')"
    pending="$(echo "$balance" | jq -r '.trusted_pending // "0"')"
    untrusted_pending="$(echo "$balance" | jq -r '.untrusted_pending // "0"')"

    info "Confirmed:         ${confirmed} sats"
    info "Trusted pending:   ${pending} sats"
    info "Untrusted pending: ${untrusted_pending} sats"
}

# ─────────────────────────────────────────────────────────
# Initialization — load existing state
# ─────────────────────────────────────────────────────────

if [[ -f "$STATE_FILE" ]]; then
    # shellcheck disable=SC1090
    source "$STATE_FILE"
fi
