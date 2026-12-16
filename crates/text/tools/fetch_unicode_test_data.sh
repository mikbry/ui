#!/usr/bin/env bash
# Download the two pinned, unmodified Unicode 16.0.0 bidi conformance files
# into the cache directory used by the full run of tests/bidi_conformance.rs,
# and check them against data/unicode-16.0.0/SHA256SUMS.
#
# Cache directory: $MIKUI_UNICODE_DATA_DIR, else
# $XDG_CACHE_HOME/mikui/unicode-16.0.0, else $HOME/.cache/mikui/unicode-16.0.0.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
sums="$root/data/unicode-16.0.0/SHA256SUMS"
dir="${MIKUI_UNICODE_DATA_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/mikui/unicode-16.0.0}"
base="https://www.unicode.org/Public/16.0.0/ucd"

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1
  else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

mkdir -p "$dir"
for name in BidiTest.txt BidiCharacterTest.txt; do
  want="$(awk -v n="$name" '$2 == n { print $1 }' "$sums")"
  [ -n "$want" ] || { echo "no digest for $name in $sums" >&2; exit 1; }
  if [ -f "$dir/$name" ] && [ "$(sha256 "$dir/$name")" = "$want" ]; then
    echo "$name: already cached and verified"
    continue
  fi
  tmp="$(mktemp "$dir/$name.XXXXXX")"
  curl --fail --silent --show-error --location "$base/$name" --output "$tmp"
  got="$(sha256 "$tmp")"
  if [ "$got" != "$want" ]; then
    rm -f "$tmp"
    echo "$name: SHA-256 mismatch (got $got, want $want)" >&2
    exit 1
  fi
  mv "$tmp" "$dir/$name"
  echo "$name: downloaded and verified into $dir"
done
