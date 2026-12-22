#!/bin/bash
# Builds both panes of the #278 shadcn/ui parity fixture: the mikui-web wasm
# module (mikui.html's pkg/) and the Tailwind-compiled shadcn reference pane
# CSS (shadcn.html's dist/shadcn.css). See README.md for the full workflow.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"

# npm checks the dependency tree, but missing executable links need a separate check.
dependencies_ready() {
  local project="$1" tool
  shift
  for tool in "$@"; do
    [ -x "$project/node_modules/.bin/$tool" ] || return 1
  done
  npm ls --prefix "$project" --all --include=dev >/dev/null 2>&1
}

ensure_dependencies() {
  if ! dependencies_ready "$@"; then
    # npm ci clears node_modules, including the contents of a linked directory.
    if [ -L "$1/node_modules" ]; then
      echo "Cannot repair linked $1/node_modules automatically. Repair the shared install or unlink it and retry." >&2
      exit 1
    fi
    echo "Installing locked dependencies in $1..."
    npm ci --prefix "$1" --include=dev --bin-links
  fi
}

if [ -n "${TAILWIND_NODE_MODULES:-}" ]; then
  modules="$TAILWIND_NODE_MODULES"
else
  ensure_dependencies "$root/examples/web-showcase" tailwindcss
  modules="$root/examples/web-showcase/node_modules"
fi
if [ ! -f "$modules/@tailwindcss/cli/dist/index.mjs" ]; then
  echo "Missing Tailwind CLI in $modules. Check TAILWIND_NODE_MODULES or unset it to use the locked install." >&2
  exit 1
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

echo ""
echo "Done. Serve with:"
echo "  python3 -m http.server 8000 --directory examples/shadcn-parity"
echo "Then open http://localhost:8000/index.html"
