#!/bin/sh
set -eu
CLIENT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/pm-client}"
exec cargo run --release --manifest-path "$CLIENT_DIR/Cargo.toml" -- "$@"
