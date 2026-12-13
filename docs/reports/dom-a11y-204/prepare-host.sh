#!/bin/sh
# Run after generating target/contrast-pkg. No browser/dependencies in this bundle.
set -eu
node --input-type=module -e '
  import { readFileSync } from "node:fs";
  import assert from "node:assert/strict";
  const wasm = readFileSync("target/contrast-pkg/web_recipe_smoke_bg.wasm");
  for (const prefix of [process.env.HOME, "/Users/", ".codex/worktrees/"].filter(Boolean))
    assert(!wasm.includes(Buffer.from(prefix)), "Rebuild WASM with source-path remapping before sharing");
'
destination=target/dom-a11y-host
mkdir -p "$destination/examples/web-recipe-smoke" "$destination/crates/web" "$destination/target/contrast-pkg"
for file in examples/web-recipe-smoke/check-dom-a11y.mjs examples/web-recipe-smoke/contrast.html crates/web/styles.css crates/web/high-contrast.css target/contrast-pkg/web_recipe_smoke.js target/contrast-pkg/web_recipe_smoke_bg.wasm; do
  cp "$file" "$destination/$file"
done
cat > "$destination/README.md" <<'EOF'
# #204 default-DOM Chrome AX host run

This bundle contains the unchanged existing contrast recipe, the real Rust/WASM
default-DOM mount and the bounded AX/keyboard probe. No Rust/npm install is
needed to execute it. Requires Node 22+ and a working Chrome installation.

From this directory in an unrestricted host terminal:

```sh
shasum -a 256 -c SHA256SUMS
node examples/web-recipe-smoke/check-dom-a11y.mjs
```

CHROME_BIN overrides the executable; CHROME_EXTRA_ARGS supplies launch flags.
The probe serves only bundled files on loopback, uses a disposable browser
profile, and writes target/dom-a11y-probe/measurements.json. A passing run exits
zero with status=pass, two scale cases, complete AX steps and two rejected live
semantic negative controls. Failure/blocking exits nonzero; no skips pass.

`node examples/web-recipe-smoke/check-dom-a11y.mjs --serve` serves the same mount
for manual inspection. It does not execute assertions or establish a pass.

Chrome AX evidence does not establish physical screen-reader announcements,
native #605 observer/attachment behavior, or every P0 application screen.
EOF
(
  cd "$destination"
  shasum -a 256 README.md examples/web-recipe-smoke/check-dom-a11y.mjs examples/web-recipe-smoke/contrast.html crates/web/styles.css crates/web/high-contrast.css target/contrast-pkg/web_recipe_smoke.js target/contrast-pkg/web_recipe_smoke_bg.wasm > SHA256SUMS
)
tar -czf target/dom-a11y-host.tar.gz -C "$destination" \
  README.md SHA256SUMS examples/web-recipe-smoke/check-dom-a11y.mjs \
  examples/web-recipe-smoke/contrast.html crates/web/styles.css \
  crates/web/high-contrast.css target/contrast-pkg/web_recipe_smoke.js \
  target/contrast-pkg/web_recipe_smoke_bg.wasm
printf '%s\n' 'Prepared target/dom-a11y-host.tar.gz (relative paths only)'
