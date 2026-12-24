#!/bin/bash
# Builds both panes of the #278 shadcn/ui parity fixture: the mikui-web wasm
# module (mikui.html's pkg/) and the Tailwind-compiled shadcn reference pane
# CSS (shadcn.html's dist/shadcn.css). See README.md for the full workflow.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"

# npm ls checks version ranges, so also check the exact lock used by this build.
lock_matches() {
  local lock="$1/package-lock.json" snapshot="$1/node_modules/.parity-package-lock.json"
  local metadata="$1/node_modules/.package-lock.json"
  if [ -f "$snapshot" ]; then
    cmp -s "$lock" "$snapshot" || return 1
    # A separate npm install can replace packages without removing our snapshot.
    [ -f "$metadata" ] || return 0
  fi

  # npm's hidden lock omits the root and optional packages for other platforms.
  [ -f "$metadata" ] || return 1
  node - "$lock" "$metadata" <<'NODE'
const { readFileSync } = require('node:fs')
const [locked, installed] = process.argv.slice(2).map(file => JSON.parse(readFileSync(file, 'utf8')).packages)
for (const name of new Set([...Object.keys(locked), ...Object.keys(installed)])) {
  const expected = locked[name]
  const actual = installed[name]
  if (!name || (!actual && expected?.optional)) continue
  if (!expected || !actual || expected.version !== actual.version) process.exit(1)
  // A registry mirror may serve the same pinned tarball from another URL.
  if (expected.integrity !== actual.integrity) process.exit(1)
  if (!expected.integrity && expected.resolved !== actual.resolved) process.exit(1)
}
NODE
}

# Optional native packages can be absent even when npm ls succeeds.
tailwind_ready() (
  # Resolve both fixture imports from this install, even when called from a
  # different checkout. Disable source scanning for this small compilation.
  CDPATH='' cd -- "$1" || return 1
  [ -f tailwindcss/package.json ] || return 1
  printf '%s\n' '@import "tailwindcss" source(none);' '@import "tailwindcss/utilities.css" source(none);' |
    node ./@tailwindcss/cli/dist/index.mjs -i - --minify >/dev/null
)

dependencies_ready() {
  local project="$1" tool
  shift
  npm ls --prefix "$project" --all --include=dev >/dev/null || return 1
  for tool in "$@"; do
    [ -x "$project/node_modules/.bin/$tool" ] || return 1
    case "$tool" in
      esbuild) "$project/node_modules/.bin/esbuild" --version >/dev/null || return 1 ;;
      tailwindcss) tailwind_ready "$project/node_modules" || return 1 ;;
    esac
  done
}

ensure_dependencies() {
  local snapshot="$1/node_modules/.parity-package-lock.json"
  if ! lock_matches "$1" 2>/dev/null || ! dependencies_ready "$@" 2>/dev/null; then
    # npm ci clears node_modules, including the contents of a linked directory.
    if [ -L "$1/node_modules" ]; then
      echo "Cannot repair linked $1/node_modules automatically. Repair the shared install or unlink it and retry." >&2
      exit 1
    fi
    echo "Installing locked dependencies in $1..."
    npm ci --prefix "$1" --include=dev --include=optional --bin-links
    if ! dependencies_ready "$@"; then
      echo "Dependencies in $1 still fail verification after installation." >&2
      exit 1
    fi
  fi
  if [ ! -L "$1/node_modules" ] && [ ! -L "$snapshot" ] && [ ! -e "$snapshot" ]; then
    cp "$1/package-lock.json" "$snapshot"
  fi
}

if [ -n "${TAILWIND_NODE_MODULES:-}" ]; then
  modules="$TAILWIND_NODE_MODULES"
  if ! tailwind_ready "$modules" 2>/dev/null; then
    echo "Cannot compile the Tailwind imports with TAILWIND_NODE_MODULES=$modules. Repair it or unset it to use the locked install." >&2
    exit 1
  fi
else
  ensure_dependencies "$root/examples/web-showcase" tailwindcss
  modules="$root/examples/web-showcase/node_modules"
fi
# The override may be relative or point to the fixture's own node_modules link.
modules="$(CDPATH='' cd -- "$modules" && pwd -P)"
cli="$modules/@tailwindcss/cli/dist/index.mjs"

ensure_dependencies "$here/reference" esbuild
ensure_dependencies "$here/viewer-reference" esbuild tailwindcss
npm run build --prefix "$here/viewer-reference"

echo "Building the mikui-web pane (wasm)..."
wasm-pack build "$here" --target web --dev --no-opt --out-dir pkg

# #277: the opt-in WebGPU canvas pane. A *separate* wasm-pack build (its own
# `#[wasm_bindgen]` entry point, `canvas_start` — see src/lib.rs's
# `canvas_demo` module) so the DOM pane's own pkg/ above stays free of
# mikui-graphics/wgpu.
echo "Building the WebGPU canvas pane (wasm)..."
wasm-pack build "$here" --target web --dev --no-opt --out-dir pkg-canvas --features webgpu-canvas

echo "Compiling the shadcn/ui reference pane CSS..."
# `@import "tailwindcss"` resolves against the input file's directory, so
# this example's own node_modules is a symlink to web-showcase's install
# (same trick as examples/web-recipe-smoke/check-cascade.mjs's temp-dir
# symlink) rather than a second npm install. Never committed — see
# .gitignore.
ln -sfn "$modules" "$here/node_modules"
mkdir -p "$here/dist"
node "$cli" -i "$here/shadcn-source.css" -o "$here/dist/shadcn.css" --minify

node "$cli" -i "$here/viewer-layout.css" -o "$here/dist/viewer-layout.css"
node "$here/build-viewer-sources.mjs"

# Real React/Radix Checkbox reference.
"$here/reference/node_modules/.bin/esbuild" "$here/reference/checkbox-entry.tsx" --bundle --format=esm --alias:cn="$here/reference/cn.ts" --outfile="$here/dist/checkbox-reference.js"

# #276: record the source and bundle identity this build corresponds to, so a
# later run can tell whether the served bundle still matches the source.
node "$here/provenance.mjs" --stamp

# Last, once every output is in place: give this build its own viewer address.
node "$here/stamp-build.mjs"

echo ""
echo "Done. Serve with:"
echo "  python3 -m http.server 8000 --directory examples/shadcn-parity"
echo "Then open http://localhost:8000/index.html"
