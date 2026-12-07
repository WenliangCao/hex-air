#!/bin/sh
# sign.sh <Hex Air.app>: signs the bundle with this Mac's Developer ID. One
# identity keeps macOS permissions and the Keychain item across builds.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
bundle=$1
identity=$(security find-identity -v -p codesigning | awk -F'"' '/Developer ID Application/ { print $2; exit }')
[ -n "$identity" ] || { echo "no Developer ID Application identity in the keychain" >&2; exit 1; }
bundle_id=$(plutil -extract CFBundleIdentifier raw "$bundle/Contents/Info.plist")

sign() { codesign --force --timestamp --options runtime --sign "$identity" "$@"; }
sign "$bundle/Contents/Library/HexMicrophone.driver"
sign --identifier "$bundle_id.scrawl-helper" "$bundle/Contents/MacOS/scrawl-helper"
sign --entitlements "$root/.github/release/hex.entitlements" "$bundle"
codesign --verify --deep --strict "$bundle"
