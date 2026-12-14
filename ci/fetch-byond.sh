#!/bin/sh
# Fetch and unpack a BYOND build for tests that run worlds:
#
#     ci/fetch-byond.sh VERSION linux|windows DIRECTORY
#
# VERSION is a full BYOND build (such as 516.1689) listed in ci/byond.sha256.
# The build is unpacked into DIRECTORY/byond (containing bin/). If DIRECTORY
# already holds this build, the script leaves it untouched. Otherwise, it
# deletes and recreates DIRECTORY.
#
# Tries the BYOND build mirror first (override with BYOND_MIRROR), then
# byond.com, and verifies the SHA-256 checksum against ci/byond.sha256 before
# unpacking.
set -eu
[ $# -eq 3 ] || { sed -n '2,13p' "$0" >&2; exit 2; }
version=$1 os=$2 dest=$3
case "$os" in
	linux) zip=${version}_byond_linux.zip ;;
	windows) zip=${version}_byond.zip ;;
	*) echo "$0: \"$os\" is neither linux nor windows" >&2; exit 2 ;;
esac
major=${version%%.*}

expected=$(sed -n "s/^\([0-9a-f]\{64\}\)  $zip\$/\1/p" "$(dirname "$0")/byond.sha256")
[ -n "$expected" ] || { echo "ci/byond.sha256 has no hash for $zip" >&2; exit 1; }

if [ -d "$dest/byond/bin" ] && [ "$(cat "$dest/sha256" 2>/dev/null)" = "$expected" ]; then
	echo "$dest has BYOND $version for $os already"
	exit 0
fi

rm -rf "$dest"
mkdir -p "$dest"
for url in "${BYOND_MIRROR:-https://byond-builds.dm-lang.org}/$major/$zip" "https://www.byond.com/download/build/$major/$zip"; do
	echo "fetching $url"
	if curl -fsSL --retry 2 -A "auxtools tests" -o "$dest/$zip" "$url"; then
		actual=$(sha256sum "$dest/$zip" | cut -c 1-64)
		[ "$actual" = "$expected" ] && break
		echo "SHA-256 mismatch for $zip: got $actual, expected $expected" >&2
	fi
	rm -f "$dest/$zip"
done
[ -f "$dest/$zip" ] || { echo "couldn't fetch $zip" >&2; exit 1; }

if command -v unzip >/dev/null 2>&1; then
	unzip -q "$dest/$zip" -d "$dest"
else
	ZIP="$dest/$zip" DEST="$dest" powershell -NoProfile -Command '$ProgressPreference = "SilentlyContinue"; Expand-Archive -LiteralPath $env:ZIP -DestinationPath $env:DEST -Force'
fi
rm "$dest/$zip"
[ -d "$dest/byond/bin" ] || { echo "$zip has no byond/bin" >&2; exit 1; }
echo "$expected" >"$dest/sha256"
echo "BYOND $version for $os is in $dest/byond"
