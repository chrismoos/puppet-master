#!/bin/sh
# Builds the native client as a Developer ID signed, notarized and stapled
# disk image ready to distribute, and prints its path.
set -eu

client_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
profile=${PM_NOTARY_PROFILE:-}
if [ -z "$profile" ]; then
    printf '%s\n' 'Set PM_NOTARY_PROFILE to a notarytool keychain profile (xcrun notarytool store-credentials).' >&2
    exit 1
fi

bundle=$("$client_dir/bundle-macos.sh")
if ! codesign --display --verbose=2 "$bundle" 2>&1 | grep -q '^Authority=Developer ID Application:'; then
    printf '%s\n' 'The bundle is not signed with a Developer ID Application certificate. Set APPLE_TEAM_ID or APPLE_SIGNING_IDENTITY to one.' >&2
    exit 1
fi
identity=$(codesign --display --verbose=2 "$bundle" 2>&1 | sed -n 's/^Authority=\(Developer ID Application:.*\)$/\1/p' | head -n 1)
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$bundle/Contents/Info.plist")

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Notarizes a zip or disk image and fails unless Apple accepts it, printing
# Apple's log for a rejected submission.
notarize() {
    result=$(xcrun notarytool submit "$1" --keychain-profile "$profile" --wait --output-format json)
    if ! printf '%s' "$result" | grep -q '"status" *: *"Accepted"'; then
        printf 'Notarization did not accept %s: %s\n' "$1" "$result" >&2
        submission=$(printf '%s' "$result" | sed -n 's/.*"id" *: *"\([^"]*\)".*/\1/p')
        if [ -n "$submission" ]; then
            xcrun notarytool log "$submission" --keychain-profile "$profile" >&2 || true
        fi
        exit 1
    fi
}

ditto -c -k --keepParent "$bundle" "$work/app.zip"
notarize "$work/app.zip" >&2
xcrun stapler staple "$bundle" >&2

dist=${PM_CLIENT_DIST:-"$client_dir/dist"}
mkdir -p "$dist"
# Re-zip after stapling so the in-app updater downloads an archive whose bundle
# already carries its notarization ticket.
pkg_version=${PM_CLIENT_VERSION:-$version}
zip="$dist/Puppet-Master-$pkg_version-aarch64-apple-darwin.zip"
rm -f "$zip"
ditto -c -k --keepParent "$bundle" "$zip"

mkdir "$work/image"
ditto "$bundle" "$work/image/Puppet Master.app"
ln -s /Applications "$work/image/Applications"
dmg="$dist/Puppet-Master-$pkg_version.dmg"
rm -f "$dmg"
hdiutil create -volname "Puppet Master" -srcfolder "$work/image" -fs HFS+ -format UDZO "$dmg" >&2
codesign --force --sign "$identity" --timestamp "$dmg" >&2
notarize "$dmg" >&2
xcrun stapler staple "$dmg" >&2
spctl --assess --type open --context context:primary-signature "$dmg" >&2
printf '%s\n' "$dmg"
