#!/bin/bash
# Builds both panes of the #278 shadcn/ui parity fixture: the mikui-web wasm
# module (mikui.html's pkg/) and the Tailwind-compiled shadcn reference pane
# CSS (shadcn.html's dist/shadcn.css). See README.md for the full workflow.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"

if [ ! -x "$here/reference/node_modules/.bin/esbuild" ]; then
  echo "Install the locked Checkbox reference with 'npm ci --prefix examples/shadcn-parity/reference'." >&2
  exit 1
fi

if [ ! -x "$here/viewer-reference/node_modules/.bin/esbuild" ]; then
  echo "Install the locked Button reference with 'npm ci --prefix examples/shadcn-parity/viewer-reference'." >&2
  exit 1
fi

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
modules="${TAILWIND_NODE_MODULES:-$root/examples/web-showcase/node_modules}"
cli="$modules/@tailwindcss/cli/dist/index.mjs"
if [ ! -f "$cli" ]; then
  echo "Install examples/web-showcase dependencies with 'npm ci --prefix examples/web-showcase', or set TAILWIND_NODE_MODULES." >&2
  exit 1
fi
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

# Real React/Radix Checkbox reference; install its lockfile with npm ci first.
"$here/reference/node_modules/.bin/esbuild" "$here/reference/checkbox-entry.tsx" --bundle --format=esm --alias:cn="$here/reference/cn.ts" --outfile="$here/dist/checkbox-reference.js"

# #276: record the source and bundle identity this build corresponds to, so a
# later run can tell whether the served bundle still matches the source.
node "$here/provenance.mjs" --stamp

echo ""
echo "Done. Serve with:"
echo "  python3 -m http.server 8000 --directory examples/shadcn-parity"
echo "Then open http://localhost:8000/index.html"
