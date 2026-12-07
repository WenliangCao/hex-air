#!/bin/sh
# Builds Hex Air.app, ad-hoc signed, and prints its path. It wraps upstream's
# scripts/build-app.sh, so packaging changes there arrive with every merge,
# then gives the bundle Hex Air's identity. install.sh signs and installs it.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
name="Hex Air"
bundle_id=$(sed -n 's/^pub const HEX_AIR_BUNDLE_ID: &str = "\(.*\)";$/\1/p' "$root/src/app_paths.rs")
[ -n "$bundle_id" ] || { echo "no HEX_AIR_BUNDLE_ID in src/app_paths.rs" >&2; exit 1; }

# Upstream's script copies scrawl-helper from target/release, but under
# huacnlee/cargo's directory layout crates/capture/build.rs leaves it elsewhere.
# Build that crate first, with upstream's settings, and put the helper there.
helper_dir=$(MACOSX_DEPLOYMENT_TARGET=15.0 SCRAWL_HELPER_PLIST="$root/packaging/macos/scrawl-helper-Info.plist" \
  cargo build --locked --release -p scrawl-capture --message-format=json-render-diagnostics --manifest-path "$root/Cargo.toml" |
  sed -n '/"reason":"build-script-executed"/s/.*#scrawl-capture@.*"out_dir":"\([^"]*\)".*/\1/p')
mkdir -p "$root/target/release"
cp "$helper_dir/scrawl-helper" "$root/target/release/scrawl-helper"

# The version is Hex Air's own, from its newest notes; Cargo.toml keeps Hex's.
version=$(sed -n 's/^## \([0-9][0-9.]*\) .*/\1/p' "$root/CHANGELOG.md" | head -n 1)
[ -n "$version" ] || { echo "no version in CHANGELOG.md" >&2; exit 1; }
# release.sh publishes only a build of the commit it tags.
commit=$(git -C "$root" rev-parse HEAD)
[ -z "$(git -C "$root" status --porcelain)" ] || commit="$commit-dirty"

# HEX_AIR marks the binary (src/app_paths.rs). The stable channel keeps
# developer tools hidden, as in a released Hex.
output=$(HEX_AIR=1 HEX_VERSION="$version" HEX_BUILD_CHANNEL=stable HEX_RELEASE_UNSIGNED=1 "$root/scripts/build-app.sh")
built=$(printf '%s\n' "$output" | tail -n 1)
bundle="$root/target/app/$name.app"
rm -rf "$bundle"
mv "$built" "$bundle"

plist="$bundle/Contents/Info.plist"
set_text() { plutil -replace "$1" -string "$2" "$plist"; }
# The permission prompts and the document type name the app too.
plutil -convert xml1 "$plist"
perl -pi -e 's/\bHex\b(?! Air)/Hex Air/g if /<string>/' "$plist"
set_text CFBundleIdentifier "$bundle_id"
set_text CFBundleName "$name"
set_text CFBundleDisplayName "$name"
set_text HexAirCommit "$commit"
set_text NSMicrophoneUsageDescription "Hex Air uses your microphone for dictation. With a cloud model, the audio goes to the server you set up."
set_text NSAudioCaptureUsageDescription "Hex Air records the other participants' audio only while you record a meeting. With a cloud model, it goes to the server you set up."
/usr/libexec/PlistBuddy -c "Set :CFBundleURLTypes:0:CFBundleURLName $bundle_id" "$plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleURLTypes:0:CFBundleURLSchemes:0 hex-air" "$plist"

codesign --force --sign - --identifier "$bundle_id.scrawl-helper" "$bundle/Contents/MacOS/scrawl-helper"
codesign --force --sign - --entitlements "$root/.github/release/hex.entitlements" "$bundle"
codesign --verify --deep --strict "$bundle"
echo "$bundle"
