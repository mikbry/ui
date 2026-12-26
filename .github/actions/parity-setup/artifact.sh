#!/bin/bash
# Passes the build of `examples/shadcn-parity/build.sh` from one job to the
# others. A tar keeps modes, times and links.
#
#   artifact.sh pack <file.tar.gz>     in the checkout that was built
#   artifact.sh unpack <file.tar.gz>   in a fresh checkout of the same commit
set -euo pipefail

root="$(CDPATH='' cd -- "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd -P)"
parity=examples/shadcn-parity

# Everything build.sh writes. `pkg` holds the build stamp that provenance.mjs
# reads, and `toolingIdentity` reads Tailwind from web-showcase.
outputs=(
  "$parity/pkg"
  "$parity/pkg-canvas"
  "$parity/dist"
  "$parity/viewer-reference/dist"
  "$parity/viewer-reference/node_modules"
  "$parity/reference/node_modules"
  examples/web-showcase/node_modules
)

file="${2:?usage: artifact.sh pack|unpack <file>}"
case "${1:-}" in
  pack)
    for output in "${outputs[@]}"; do
      [ -d "$root/$output" ] || { echo "Not built: $output is missing" >&2; exit 1; }
    done
    tar -czf "$file" -C "$root" "${outputs[@]}"
    ;;
  unpack)
    tar -xzpf "$file" -C "$root"
    # build.sh links this by absolute path; the link is made again here.
    ln -sfn ../web-showcase/node_modules "$root/$parity/node_modules"
    ;;
  *)
    echo "usage: artifact.sh pack|unpack <file>" >&2
    exit 1
    ;;
esac
