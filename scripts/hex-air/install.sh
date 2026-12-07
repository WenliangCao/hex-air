#!/bin/sh
# Downloads the newest Hex Air build from GitHub Actions (or the run ID given),
# signs it with this Mac's Developer ID, and installs it in /Applications. One
# signing identity keeps macOS permissions and the Keychain item across builds.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
app="/Applications/Hex Air.app"
cd "$root"

repo=$(git remote get-url origin | sed -e 's#^.*github.com[:/]##' -e 's#\.git$##')
run=${1:-$(gh run list --repo "$repo" --workflow hex-air.yml --status success --limit 1 --json databaseId --jq '.[0].databaseId')}
[ -n "$run" ] || { echo "no successful Hex Air build" >&2; exit 1; }
identity=$(security find-identity -v -p codesigning | awk -F'"' '/Developer ID Application/ { print $2; exit }')
[ -n "$identity" ] || { echo "no Developer ID Application identity in the keychain" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
gh run download "$run" --repo "$repo" --name hex-air-macos-arm64 --dir "$work"
ditto -x -k "$work/Hex-Air.zip" "$work/app"
bundle="$work/app/Hex Air.app"
bundle_id=$(plutil -extract CFBundleIdentifier raw "$bundle/Contents/Info.plist")

sign() { codesign --force --timestamp --options runtime --sign "$identity" "$@"; }
sign "$bundle/Contents/Library/HexMicrophone.driver"
sign --identifier "$bundle_id.scrawl-helper" "$bundle/Contents/MacOS/scrawl-helper"
sign --entitlements "$root/.github/release/hex.entitlements" "$bundle"
codesign --verify --deep --strict "$bundle"

if pgrep -f "$app/Contents/MacOS/hex" >/dev/null; then
  echo "Quit Hex Air first, then run this again." >&2
  exit 1
fi
rm -rf "$app"
ditto "$bundle" "$app"
echo "Installed $app ($("$app/Contents/MacOS/hex" --version), run $run)"
