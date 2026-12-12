# Public web recipe browser smoke

## Isolated Aspect Ratio case (#583)

`aspect-ratio.html` mounts the shared `AspectRatio` through the public web
wrapper beside the static wrapper/content markup from shadcn's Radix reference.
It uses the original percentage-padding/absolute-inset styling, with no npm
dependencies, showcase CSS, or changes to the parity fixture used by #687.
This verifies layout parity; it does not execute React or import Radix at runtime.

```sh
wasm-pack build examples/web-recipe-smoke --target web --dev --no-opt --out-dir ../../target/aspect-ratio-pkg
node examples/web-recipe-smoke/check-aspect-ratio.mjs
```

The runner serves only the isolated case and generated WASM package, checks
16:9, square and 9:16 at widths 320, 160, 96 and zero, checks child activation
and overflowing content, and saves `target/aspect-ratio-browser.png` and
`target/aspect-ratio-dom.html`. Set `CHROME_BIN` to select Chromium.
Sizing classes belong on an enclosing `View`; `AspectRatio::class` styles the
inner content, as in shadcn/Radix. Image fitting is separate from the frame.

The native companion uses the existing capture wrapper:

```sh
cargo run -p wgpu-screenshot --features offscreen --bin aspect-ratio-screenshot --locked
```

It checks six ratios at constrained widths 160 and 80 against shared layout
and real GPU readback, saving `target/aspect-ratio-native.png`.

For console, `cargo run -p console-showcase --bin aspect-ratio --locked` uses
the existing noninteractive console wrapper. The three 10-column frames
reserve 3, 5 and 9 terminal rows (8×16 logical-pixel cells, rounding up),
fitting together in the default 80×24 terminal. Conformance tests also check
20-column frames reserving 6, 10 and 18 rows.
Terminals with different cell proportions may look different. Content taller
than a frame remains readable and extends the line stream; the console does
not emulate overlapping pixel boxes. Text lines fit the frame width; existing
interactive control rendering and identities remain intact.

Sources: [shadcn Radix documentation](https://ui.shadcn.com/docs/components/radix/aspect-ratio),
[shadcn wrapper](https://github.com/shadcn-ui/ui/blob/main/apps/v4/registry/new-york-v4/ui/aspect-ratio.tsx),
[Radix original styling](https://github.com/radix-ui/primitives/blob/main/packages/react/aspect-ratio/src/aspect-ratio.tsx).

## Default component recipe

This standalone consumer uses `mikui_web::Mikui`, shared `Card`/`Button` builders,
and `mikui_web::DEFAULT_COMPONENT_CSS`. It imports no showcase CSS or components
and requires no npm dependencies or Tailwind compilation.

From the repository root, using the Rust toolchain with the WASM target installed:

```sh
wasm-pack build examples/web-recipe-smoke --target web --dev --no-opt --out-dir pkg
python3 -m http.server 8000 --directory examples/web-recipe-smoke
```

Open `http://localhost:8000`. The page reports `PASS` (and sets
`document.documentElement.dataset.smoke` to `pass`) only after checking default
computed fill/foreground/border/radius/shadow, application CSS variable and class
overrides, child inheritance, disabled opacity, browser overlap hit ordering,
and click dispatch. Failure reports `FAIL` with the assertion and stack.
It uses `elementFromPoint` followed by native `.click()` to exercise browser hit
selection and native disabled semantics; this is not a trusted OS input test.

For an automated smoke, a headless Chromium invocation can use `--dump-dom
--virtual-time-budget=10000` against the served URL; require `data-smoke="pass"`
in its output. `pkg/` is generated and ignored. `cargo test -p mikui-web` is a
separate host-only contract suite and does not replace this browser check.

## Tailwind cascade regression

The separate CSS-only fixture compiles the public recipe with the showcase's
locked Tailwind 4 dependencies, then checks computed styles in headless Chrome.
It needs Node/npm and Chrome, but no WASM build or additional npm dependencies:

```sh
npm ci --prefix examples/web-showcase
node examples/web-recipe-smoke/check-cascade.mjs
```

Set `CHROME_BIN` to your Chromium executable if needed (defaults to Google
Chrome's standard macOS path or `google-chrome` on Linux). To reuse an existing
installation, set `TAILWIND_NODE_MODULES` to its absolute `node_modules` path.
The script copies CSS into a temporary directory and creates an absolute
`node_modules` symlink only there; it does not alter the dependency installation.

The checks cover the standalone Tailwind recipe, the actual showcase CSS entry
point (with normalized theme tokens), and the unchanged Tailwind-free recipe.
They assert Card's computed border/fill/foreground/radius/shadow, disabled
opacity and pointer behavior, theme variables, and consumer overrides from
unlayered rules, the `components` layer, and actual generated Tailwind utilities.
A negative control compiles the old recipe-before-Tailwind ordering and must
fail the Card border assertion, proving this regression is detected.

If a sandbox prevents Chrome subprocesses, run the command outside that sandbox.
Alternatively, `node examples/web-recipe-smoke/check-cascade.mjs --build-only`
prints and retains the compiled fixture directory. Open `tailwind.html`,
`showcase.html`, and `plain.html` there in Chrome; each must report `PASS` and
`data-smoke="pass"`. `regressed.html` must report
`FAIL: Error: Card border survives base reset`. These pages work with `file://`
and require no server or network. Remove the printed temporary directory after
inspection. Compilation alone is not a passing browser regression check.
