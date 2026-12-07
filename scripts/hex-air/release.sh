#!/bin/sh
# Publishes the app scripts/hex-air/build-app.sh made as a GitHub release. Its
# version and notes are CHANGELOG.md's newest section, which must name the
# official Hex release this one is built on. Pass --check to stop before
# publishing.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
cd "$root"
fail() { echo "$1" >&2; exit 1; }

repo=$(git remote get-url origin | sed -e 's#^.*github.com[:/]##' -e 's#\.git$##')
plist="target/app/Hex Air.app/Contents/Info.plist"
version=$(sed -n 's/^## \([0-9][0-9.]*\) .*/\1/p' CHANGELOG.md | head -n 1)
hex=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
commit=$(git rev-parse HEAD)

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
awk '/^## /{ if (++n == 2) exit; next } n' CHANGELOG.md > "$work/notes.md"

[ -z "$(git status --porcelain)" ] || fail "commit your changes first"
grep -qF "**Based on [Hex $hex](https://github.com/anomalyco/hex/releases/tag/v$hex).**" "$work/notes.md" ||
  fail "CHANGELOG.md's $version must say it is based on Hex $hex"
git fetch --quiet upstream dev "refs/tags/v$hex:refs/tags/v$hex"
[ "$(git merge-base HEAD upstream/dev)" = "$(git rev-parse "v$hex^{commit}")" ] ||
  fail "this is not built on exactly Hex $hex: merge upstream's v$hex tag, not its dev branch"
[ "$(plutil -extract HexAirCommit raw "$plist")" = "$commit" ] ||
  fail "run scripts/hex-air/build-app.sh for this commit first"

ditto "target/app/Hex Air.app" "$work/Hex Air.app"
scripts/hex-air/sign.sh "$work/Hex Air.app"
zip="$work/Hex-Air-$version-macos-arm64.zip"
ditto -c -k --keepParent "$work/Hex Air.app" "$zip"
echo "Hex Air $version, based on Hex $hex, $(du -h "$zip" | cut -f1 | tr -d ' ')"
[ "${1:-}" != --check ] || exit 0

git fetch --quiet origin main
[ "$(git rev-parse origin/main)" = "$commit" ] || fail "push main first"
gh release create "v$version" "$zip" --repo "$repo" --target "$commit" \
  --title "Hex Air $version" --notes-file "$work/notes.md"
