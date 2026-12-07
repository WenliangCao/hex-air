#!/bin/sh
# Signs the app scripts/hex-air/build-app.sh made with this Mac's Developer ID
# and installs it in /Applications. Given a run ID, it installs that GitHub
# Actions build instead.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
app="/Applications/Hex Air.app"
cd "$root"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
bundle="$work/Hex Air.app"
if [ $# -gt 0 ]; then
  repo=$(git remote get-url origin | sed -e 's#^.*github.com[:/]##' -e 's#\.git$##')
  gh run download "$1" --repo "$repo" --name hex-air-macos-arm64 --dir "$work"
  ditto -x -k "$work/Hex-Air.zip" "$work"
else
  ditto "target/app/Hex Air.app" "$bundle"
fi
scripts/hex-air/sign.sh "$bundle"

if pgrep -f "$app/Contents/MacOS/hex" >/dev/null; then
  echo "Quit Hex Air first, then run this again." >&2
  exit 1
fi
rm -rf "$app"
ditto "$bundle" "$app"
echo "Installed $app ($("$app/Contents/MacOS/hex" --version))"
