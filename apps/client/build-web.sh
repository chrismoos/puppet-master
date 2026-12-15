#!/bin/sh
set -eu
CLIENT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
REPO_ROOT=$(CDPATH= cd -- "$CLIENT_DIR/../.." && pwd)
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/pm-client}"
mkdir -p "$CARGO_TARGET_DIR"
CARGO_TARGET_DIR=$(CDPATH= cd -- "$CARGO_TARGET_DIR" && pwd)
export CARGO_TARGET_DIR

# Strip host checkout, target, Cargo, Rustup, and home paths from panic metadata
# in the shipped WASM binary without sacrificing the incremental build cache.
# rustc evaluates --remap-path-prefix last-match-wins, so list $HOME first and
# more specific paths after it.
SEP=$(printf '\037')
CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"
RUSTUP_HOME_DIR="${RUSTUP_HOME:-$HOME/.rustup}"
REMAP_FLAGS=""
if [ -n "${HOME:-}" ] && [ "$HOME" != "/" ]; then
    REMAP_FLAGS="--remap-path-prefix=${HOME}=/home${SEP}"
fi
REMAP_FLAGS="${REMAP_FLAGS}--remap-path-prefix=${CARGO_TARGET_DIR}=/target${SEP}--remap-path-prefix=${CARGO_HOME_DIR}=/cargo${SEP}--remap-path-prefix=${RUSTUP_HOME_DIR}=/rustup${SEP}--remap-path-prefix=${REPO_ROOT}=/src"
if [ -n "${CARGO_ENCODED_RUSTFLAGS:-}" ]; then
    export CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS}${SEP}${REMAP_FLAGS}"
elif [ -n "${RUSTFLAGS:-}" ]; then
    EXISTING_ENCODED=$(printf '%s' "$RUSTFLAGS" | tr ' ' '\037')
    export CARGO_ENCODED_RUSTFLAGS="${EXISTING_ENCODED}${SEP}${REMAP_FLAGS}"
    unset RUSTFLAGS
else
    export CARGO_ENCODED_RUSTFLAGS="${REMAP_FLAGS}"
fi

cd "$CLIENT_DIR"
rustup target add wasm32-unknown-unknown
cargo build --profile wasm-release --target wasm32-unknown-unknown --manifest-path Cargo.toml
wasm-bindgen --remove-name-section --target web --out-name pm_client --out-dir web/pkg "$CARGO_TARGET_DIR/wasm32-unknown-unknown/wasm-release/pm-client.wasm"
npm ci --no-audit --no-fund
npm exec vite build
