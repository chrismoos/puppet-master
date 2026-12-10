#!/bin/sh
set -eu
CLIENT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/pm-client}"
cd "$CLIENT_DIR"
rustup target add wasm32-unknown-unknown
cargo build --profile wasm-release --target wasm32-unknown-unknown --manifest-path Cargo.toml
wasm-bindgen --remove-name-section --target web --out-name pm_client --out-dir web/pkg "$CARGO_TARGET_DIR/wasm32-unknown-unknown/wasm-release/pm-client.wasm"
npm ci --no-audit --no-fund
npm exec vite build
