#!/bin/sh
# Builds Hex Air.app, ad-hoc signed, and prints its path. It wraps upstream's
# scripts/build-app.sh, so packaging changes there arrive with every merge,
# then gives the bundle Hex Air's identity. Runs in CI
# (.github/workflows/hex-air.yml); install.sh signs the result.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
name="Hex Air"
bundle_id=$(sed -n 's/^pub const HEX_AIR_BUNDLE_ID: &str = "\(.*\)";$/\1/p' "$root/src/app_paths.rs")
[ -n "$bundle_id" ] || { echo "no HEX_AIR_BUNDLE_ID in src/app_paths.rs" >&2; exit 1; }

# huacnlee/cargo builds outside target/, so crates/capture/build.rs leaves
# scrawl-helper in that directory, not in target/release where upstream's script
# copies it from. Link the two.
build_dir=$(cargo metadata --no-deps --locked --format-version 1 --manifest-path "$root/Cargo.toml" | plutil -extract build_directory raw -)
if [ "$build_dir" != "$root/target" ]; then
  mkdir -p "$root/target/release"
  ln -sfn "$build_dir/release/scrawl-helper" "$root/target/release/scrawl-helper"
fi

# HEX_AIR marks the binary (src/app_paths.rs). The stable channel keeps
# developer tools hidden, as in a released Hex.
output=$(HEX_AIR=1 HEX_BUILD_CHANNEL=stable HEX_RELEASE_UNSIGNED=1 "$root/scripts/build-app.sh")
built=$(printf '%s\n' "$output" | tail -n 1)
bundle="$root/target/app/$name.app"
rm -rf "$bundle"
mv "$built" "$bundle"

plist="$bundle/Contents/Info.plist"
set_text() { plutil -replace "$1" -string "$2" "$plist"; }
set_text CFBundleIdentifier "$bundle_id"
set_text CFBundleName "$name"
set_text CFBundleDisplayName "$name"
set_text NSMicrophoneUsageDescription "Hex Air uses your microphone for dictation. With a cloud model, the audio goes to the server you set up."
set_text NSAudioCaptureUsageDescription "Hex Air records the other participants' audio only while you record a meeting. With a cloud model, it goes to the server you set up."
/usr/libexec/PlistBuddy -c "Set :CFBundleURLTypes:0:CFBundleURLName $bundle_id" "$plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleURLTypes:0:CFBundleURLSchemes:0 hex-air" "$plist"

codesign --force --sign - --identifier "$bundle_id.scrawl-helper" "$bundle/Contents/MacOS/scrawl-helper"
codesign --force --sign - --entitlements "$root/.github/release/hex.entitlements" "$bundle"
codesign --verify --deep --strict "$bundle"
echo "$bundle"
