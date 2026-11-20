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
# Internal: resolve nigiri compose strategy
# ─────────────────────────────────────────────────────────

_NIGIRI_STRATEGY=""

_nigiri_detect_strategy() {
    if [[ -n "$_NIGIRI_STRATEGY" ]]; then
        return 0
    fi

    # Strategy 1: nigiri CLI
    if command -v nigiri &>/dev/null; then
        _NIGIRI_STRATEGY="cli"
        return 0
    fi

    # Strategy 2: docker compose with nigiri dir
    if command -v docker &>/dev/null && [[ -f "$NIGIRI_DIR/docker-compose.yml" ]]; then
        _NIGIRI_STRATEGY="compose"
        return 0
    fi

    # Strategy 3: raw docker
    if command -v docker &>/dev/null; then
        _NIGIRI_STRATEGY="docker"
        return 0
    fi

    fail "No nigiri strategy found: install nigiri CLI or docker"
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

wait_for() {
    # wait_for <script_or_cmd> [timeout_secs=30] [interval_secs=0.5]
    local cmd="${1:?}"
    local timeout="${2:-30}"
    local interval="${3:-0.5}"
    local elapsed="0"

    while ! eval "$cmd" &>/dev/null; do
        sleep "$interval"
        elapsed="$(awk -v e="$elapsed" -v i="$interval" 'BEGIN { printf "%.6f", e + i }')"
        if awk -v e="$elapsed" -v t="$timeout" 'BEGIN { exit !(e > t) }'; then
            fail "Timeout after ${timeout}s waiting for: $cmd"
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

    checkout_path="$(cd "$checkout_path" && pwd)"
    local dependency_manifest="$checkout_path/Cargo.toml"
    [[ -f "$dependency_manifest" ]] || fail "Dependency manifest not found: $dependency_manifest"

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

save_state() {
    local key="$1"
    local value="$2"
    # Quote the value for safe shell sourcing
    local quoted_value
    quoted_value="'${value//\'/\'\\\'\'}'"

    if [[ -f "$STATE_FILE" ]] && grep -q "^export ${key}=" "$STATE_FILE"; then
        # Replace existing line
        if [[ "$OSTYPE" == "darwin"* ]]; then
            sed -i '' "s|^export ${key}=.*|export ${key}=${quoted_value}|" "$STATE_FILE"
        else
            sed -i "s|^export ${key}=.*|export ${key}=${quoted_value}|" "$STATE_FILE"
        fi
    else
        # Append new line
        printf "export %s=%s\n" "$key" "$quoted_value" >> "$STATE_FILE"
    fi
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
# Nigiri / Infrastructure
# ─────────────────────────────────────────────────────────

nigiri_up() {
    _nigiri_detect_strategy
    local services="${1:-bitcoin electrs electrum-ws chopsticks}"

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
            if docker compose --project-directory "$NIGIRI_DIR" --file "$NIGIRI_DIR/docker-compose.yml" ps --status running 2>/dev/null | grep -q bitcoin; then
                log "Nigiri (compose) already running"
                return 0
            fi
            log "Starting nigiri via docker compose..."
            local -a service_args=()
            read -ra service_args <<< "$services"
            docker compose --project-directory "$NIGIRI_DIR" --file "$NIGIRI_DIR/docker-compose.yml" up -d "${service_args[@]}"
            ;;
        docker)
            log "Starting nigiri via raw docker..."
            warn "Raw docker mode — ensure bitcoin container is running"
            ;;
    esac

    log "Waiting for bitcoind RPC..."
    wait_for "nigiri_rpc getblockchaininfo" 30 1

    local info
    info="$(nigiri_rpc getblockchaininfo 2>/dev/null || echo '{}')"
    local blocks chain subver

    blocks="$(echo "$info" | jq -r '.blocks // "?"')"
    chain="$(echo "$info" | jq -r '.chain // "?"')"
    subver="$(echo "$info" | jq -r '.subversion // "?"')"

    log "Bitcoin Core connected: chain=${chain} blocks=${blocks}"
    info "Subversion: ${subver}"

    # Verify regtest
    if [[ "$chain" != "regtest" ]]; then
        fail "Expected regtest chain, got: ${chain}"
    fi
}

nigiri_down() {
    _nigiri_detect_strategy
    local purge="${1:-}"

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
    local method="$1"
    shift

    _nigiri_detect_strategy

    local result
    case "$_NIGIRI_STRATEGY" in
        cli)
            if ! result="$(nigiri rpc "$method" "$@" 2>/dev/null)"; then
                return 1
            fi
            ;;
        compose|docker)
            if ! result="$(docker exec bitcoin bitcoin-cli -regtest -rpcuser="$RPC_USER" -rpcpassword="$RPC_PASS" -rpcport="$RPC_PORT" "$method" "$@" 2>/dev/null)"; then
                return 1
            fi
            ;;
    esac

    # Strip ANSI color codes that nigiri CLI emits
    printf "%s" "$result" | sed 's/\x1b\[[0-9;]*m//g'
}

nigiri_faucet() {
    local address="$1"
    local amount_btc="${2:-1}"

    log "Funding ${address:0:16}... with ${amount_btc} BTC"

    local faucet_url="http://127.0.0.1:3000/faucet"
    local payload
    payload="{\"address\":\"${address}\",\"amount\":${amount_btc}}"

    local response
    response="$(curl -s -X POST "$faucet_url" -H "Content-Type: application/json" -d "$payload" 2>/dev/null || true)"

    if [[ -z "$response" ]]; then
        fail "Faucet request failed — is chopsticks running?"
    fi

    log "Faucet response: ${response}"
}

nigiri_mine() {
    local blocks="${1:-1}"
    local addr
    addr="$(nigiri_rpc getnewaddress 2>/dev/null || echo "bcrt1q...")"

    log "Mining ${blocks} block(s)..."
    if [[ -n "$addr" && "$addr" != "bcrt1q..." ]]; then
        nigiri_rpc generatetoaddress "$blocks" "$addr" >/dev/null
    else
        nigiri_rpc -generate "$blocks" >/dev/null
    fi
}

nigiri_get_balance() {
    local address="$1"
    local minconf="${2:-1}"
    nigiri_rpc getreceivedbyaddress "$address" "$minconf" 2>/dev/null || echo "0"
}

# ─────────────────────────────────────────────────────────
# bdk-cli management
# ─────────────────────────────────────────────────────────

BDK_DATADIR="${BDK_DATADIR:-$PWD/.data/bdk}"

bdk_cli_ensure() {
    local mode="${BDK_CLI_MODE:-source}"

    # Check if already available
    if [[ -n "${BDK_BIN:-}" ]] && [[ -x "$BDK_BIN" ]]; then
        log "bdk-cli binary found: ${BDK_BIN}"
        return 0
    fi

    if command -v bdk-cli &>/dev/null && [[ "$mode" != "source" ]]; then
        BDK_BIN="$(command -v bdk-cli)"
        log "bdk-cli found in PATH: ${BDK_BIN}"
        return 0
    fi

    case "$mode" in
        # shellcheck disable=SC2119
        source) bdk_cli_build_source ;;
        release) bdk_cli_install_release "${BDK_CLI_VERSION:-}" ;;
        binary)
            if [[ -z "${BDK_BIN:-}" ]]; then
                fail "BDK_CLI_MODE=binary requires BDK_BIN to be set"
            fi
            ;;
        *)
            fail "Unknown BDK_CLI_MODE: ${mode}. Use 'source', 'release', or 'binary'."
            ;;
    esac
}

# shellcheck disable=SC2120
bdk_cli_build_source() {
    local patch_file=""
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --patch) patch_file="$2"; shift 2 ;;
            *) shift ;;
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

    # Apply optional patch
    if [[ -n "$patch_file" ]]; then
        if [[ ! -f "$patch_file" ]]; then
            fail "Patch file not found: ${patch_file}"
        fi
        log "Applying patch: ${patch_file}"
        (cd "$cli_repo" && git apply "$patch_file") || {
            fail "Failed to apply patch: ${patch_file}"
        }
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
    xprv="$(echo "$key_output" | jq -r '.xprv // .extended_prv_key // .mnemonic // empty')"

    if [[ -z "$xprv" ]]; then
        fail "Failed to generate keys. Output: ${key_output}"
    fi
    save_state "XPRV" "$xprv"

    # Derive descriptors (BIP84: wpkh, regtest path m/84h/1h/0h/{0,1})
    log "Deriving descriptors..."
    local ext_prv
    ext_prv="$(bdk_cli key derive --xprv "$xprv" --path "m/84h/1h/0h" 2>/dev/null | jq -r '.xprv')"
    local desc
    desc="wpkh(${ext_prv}/0/*)"
    local change_desc
    change_desc="wpkh(${ext_prv}/1/*)"
    save_state "DESCRIPTOR" "$desc"
    save_state "CHANGE_DESCRIPTOR" "$change_desc"
    info "Descriptor: ${desc}"

    # Configure wallet
    log "Configuring wallet..."
    rm -rf "${BDK_DATADIR:?}/${wallet_name:?}"
    bdk_cli wallet --wallet "$wallet_name" config \
        --descriptor "$desc" \
        --change_descriptor "$change_desc" \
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
