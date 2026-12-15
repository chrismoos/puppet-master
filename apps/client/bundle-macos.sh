#!/bin/sh
set -eu

if [ "$(uname -s)" != Darwin ] || [ "$(uname -m)" != arm64 ]; then
    printf '%s\n' 'Build the client application bundle on an Apple Silicon Mac.' >&2
    exit 1
fi

client_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$client_dir/../.." && pwd)
target_dir=${CARGO_TARGET_DIR:-"$HOME/.cache/pm-client"}
mkdir -p "$target_dir"
target_dir=$(CDPATH= cd -- "$target_dir" && pwd)

sep=$(printf '\037')
cargo_home_dir="${CARGO_HOME:-$HOME/.cargo}"
rustup_home_dir="${RUSTUP_HOME:-$HOME/.rustup}"
remap_flags=""
if [ -n "${HOME:-}" ] && [ "$HOME" != "/" ]; then
    remap_flags="--remap-path-prefix=${HOME}=/home${sep}"
fi
remap_flags="${remap_flags}--remap-path-prefix=${target_dir}=/target${sep}--remap-path-prefix=${cargo_home_dir}=/cargo${sep}--remap-path-prefix=${rustup_home_dir}=/rustup${sep}--remap-path-prefix=${repo_root}=/src"
if [ -n "${CARGO_ENCODED_RUSTFLAGS:-}" ]; then
    export CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS}${sep}${remap_flags}"
elif [ -n "${RUSTFLAGS:-}" ]; then
    existing_encoded=$(printf '%s' "$RUSTFLAGS" | tr ' ' '\037')
    export CARGO_ENCODED_RUSTFLAGS="${existing_encoded}${sep}${remap_flags}"
    unset RUSTFLAGS
else
    export CARGO_ENCODED_RUSTFLAGS="${remap_flags}"
fi

cargo build --release --locked --manifest-path "$client_dir/Cargo.toml" --target-dir "$target_dir" --target aarch64-apple-darwin --bin pm-client >&2
bundle="$target_dir/Puppet Master.app"
contents="$bundle/Contents"
# A fresh bundle each time: an interrupted codesign leaves temporary files
# behind that make the next signature fail.
rm -rf "$bundle"
mkdir -p "$contents/MacOS" "$contents/Resources"
install -m 755 "$target_dir/aarch64-apple-darwin/release/pm-client" "$contents/MacOS/pm-client"
install -m 644 "$client_dir/Info.plist" "$contents/Info.plist"
# The bundle version follows the client package, which is versioned on its own.
# A bundle version is numbers only, so any pre-release suffix is dropped.
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$client_dir/Cargo.toml" | head -n 1)
bundle_version=${version%%[-+]*}
/usr/libexec/PlistBuddy \
    -c "Add :CFBundleShortVersionString string $bundle_version" \
    -c "Add :CFBundleVersion string $bundle_version" \
    "$contents/Info.plist"
# Xcode 26's actool compiles the Icon Composer icon, which macOS masks and
# lights itself, plus an icns for older systems. Without it the prerendered
# icns, which carries its own rounded tile, stands in.
icon_build=$(mktemp -d)
if xcrun actool "$client_dir/icon/AppIcon.icon" --compile "$icon_build" \
    --platform macosx --minimum-deployment-target 11.0 --app-icon AppIcon \
    --output-partial-info-plist "$icon_build/partial.plist" >"$icon_build/actool.log" 2>&1 \
    && [ -f "$icon_build/Assets.car" ]; then
    install -m 644 "$icon_build/Assets.car" "$contents/Resources/Assets.car"
    if [ -f "$icon_build/AppIcon.icns" ]; then
        install -m 644 "$icon_build/AppIcon.icns" "$contents/Resources/AppIcon.icns"
    else
        install -m 644 "$client_dir/icon/AppIcon.icns" "$contents/Resources/AppIcon.icns"
    fi
else
    printf '%s\n' 'actool could not compile the app icon (it needs Xcode 26), so the bundle uses the prerendered icns.' >&2
    install -m 644 "$client_dir/icon/AppIcon.icns" "$contents/Resources/AppIcon.icns"
fi
rm -rf "$icon_build"
# A stable identity keeps the Keychain item the app saves readable across
# rebuilds. An ad-hoc signature names only one binary, so each rebuild asks.
identity=${APPLE_SIGNING_IDENTITY:-}
if [ -z "$identity" ] && [ -n "${APPLE_TEAM_ID:-}" ]; then
    identity=$(security find-identity -v -p codesigning | "$client_dir/signing-identity.sh" "$APPLE_TEAM_ID")
    if [ -z "$identity" ]; then
        printf 'No Apple Development or Developer ID certificate for team %s in the keychain.\n' "$APPLE_TEAM_ID" >&2
        exit 1
    fi
fi
# A certificate signs with the hardened runtime, as notarization requires, so
# local builds run under the same rules as a release. Only a Developer ID
# signature carries Apple's secure timestamp, which needs the network.
if [ -n "$identity" ]; then
    set -- --options runtime --entitlements "$client_dir/entitlements.plist"
    if security find-identity -v -p codesigning | grep -F -- "$identity" | grep -q '"Developer ID Application:'; then
        set -- "$@" --timestamp
    fi
else
    set --
fi
codesign --force --sign "${identity:--}" "$@" "$bundle" >&2
codesign --verify --strict "$bundle"
printf '%s\n' "$bundle"
