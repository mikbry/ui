# Bounded default-DOM accessibility coverage (#204)

Date: 2026-12-13. Source baseline: `113cce6a`. This is a coverage addition to
the existing public [#204](https://github.com/mikbry/ui/issues/204), with no
production, fixture naming, Canvas Checkbox, AppKit owner, shared host example,
dependency, default or CI changes. Physical screen-reader navigation and
announcements remain open. Native platform attachment/notification ordering
and the active observer work belong to [#605](https://github.com/mikbry/ui/issues/605).

## Existing evidence and the actual gap

The [merged #606](https://github.com/mikbry/ui/pull/606) test plan records real
Chrome execution of `aria_attrs` (19), `text_field_attrs` (2) and
`transform_attrs` (9), rather than only a WASM compile. Its runtime/a11y tests
already cover derived roles/names/actions, hidden omission, generation-safe IDs,
bounds and traversal eligibility. The DOM tests cover enabled/disabled/no-handler
buttons, actual `tabIndex`, TextField's native label/placeholder precedence at
multiple mount timings, hinted custom-node reconciliation and unhinted renderer
preservation. Those are existing results, not missing coverage recreated here.
Current CI also runs a separate Chrome wasm-bindgen browser lane; native workspace
tests do not execute wasm-only integration bodies.

The shipped [contrast probe](../../../examples/web-recipe-smoke/check-contrast.mjs)
already covers rendered colors, painted pixels, pointer/keyboard states, host CSS
zoom 1/1.5/2, persistence and recovery, and a final AX assertion for the invalid
field after reload. [Plain-font coverage](../plain-font-204/README.md) already
covers rendered font selection, layout, trusted interaction and reflow. Neither
that final AX assertion nor #606's attribute tests demonstrates AX focus/current
value and checked/pressed state transitions during a bounded keyboard journey
under both contrast preferences and scale settings.

The new [probe](../../../examples/web-recipe-smoke/check-dom-a11y.mjs) fills that
specific gap using the unchanged `contrast.html` / `src/contrast.rs` consumer.
It loads the real generated Rust/WASM package via `Mikui::run`, default DOM
backend and shipped CSS, without showcase CSS, fixture-only renaming or manual
calls to Rust action helpers. The fixture's existing host `aria-label`s for
the normal/invalid/disabled TextFields are part of this consumer contract;
this does not claim that arbitrary unlabelled fields become named automatically.

## Representative control inventory

These are representative P0 save/form/choice interactions, not an assertion that
this small consumer is the exhaustive P0 application-screen inventory.

| Existing control | Expected Chrome AX output and interaction |
| --- | --- |
| Toggle high contrast | `button`, name from existing label; pressed false/true/false; Tab focus and Space setting activation |
| Save changes | `button`, named, enabled/focusable; Enter fires exactly one real Rust callback |
| Unavailable | `button`, named, disabled; forward/reverse Tab skip; callback remains silent |
| Editable text | `textbox`, named, enabled, current value; trusted typing replaces the Tab-selected value and AX agrees with native value |
| Placeholder text | `textbox`, native placeholder computed name; keyboard focus |
| Invalid value | `textbox`, existing host name, invalid true; keyboard focus and value |
| Disabled value | `textbox`, named, disabled and skipped |
| Map / Inventory | two `radio` children of `radiogroup`, named, checked state moves both ways with Tab/Space and real Rust callbacks |
| Map unavailable / Inventory unavailable | disabled named `radio`s, second checked; forward/reverse skip |

Every snapshot resolves all 11 controls through CDP `DOM.querySelector` /
`DOM.describeNode` backend IDs into **fresh** `Accessibility.getFullAXTree`
records. The runner asserts unignored role/name/state, current value, one matching
node per DOM identity and AX/DOM agreement on focused control. With
`Accessibility.enable`, AX and backend DOM identities must stay stable within
each live mount, across preference changes, editing and selection. Radio parents
must actually be exposed radiogroups. No matching by name alone can substitute a
different same-named node.

Two fresh normal navigations exercise host CSS zoom 1 and 2. Each runs the full
trusted CDP keyboard journey in standard and high contrast, then restores
standard. Checks include focus-visible outline, nonzero layout, scaled heights,
unchanged geometry/fonts across the preference toggle, high-contrast text ≥7:1
and focus ≥3:1, exact Rust callback sequence and trusted input/focus/click events.
Document/browser-chrome Tab boundaries are allowed explicitly, disabled controls
are never an allowed stop. Page-coordinate rectangles account for normal browser
scrolling. CSS zoom is the DOM host analogue here; it does not re-prove native
#179's UI-scale contract. Existing pixel probes retain responsibility for paint.

The real mounted invalid field is then damaged by removing `aria-invalid`.
Fresh Chrome AX output must fail the same invalid=true expectation; restoring
the attribute must pass the complete snapshot again. This runs at each scale.
The runner retains the actual broken AX node, not a fabricated AX object or an
expected-failure screenshot. A wrong name/role/focus/state elsewhere fails the
normal journey with a nonzero exit; there is no passing skip.

SegmentedSelect's current DOM implementation supports Tab/Space via its native
buttons. APG arrow-key roving, a group accessible name, overlays, hidden custom
nodes, virtualized collections and other widgets/screens are outside this bounded
inventory. Browser AX/current-focus evidence is distinct from an assistive
technology consuming the tree and announcing content. No VoiceOver/NVDA/AT-SPI
navigation/listening or native accessibility action is claimed.

## Reproduce or use the prepared host artifact

From repository root, Node 22+, Chrome and the WASM Rust target installed:

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export RUSTFLAGS="--remap-path-prefix=$PWD=workspace --remap-path-prefix=$HOME/.cargo=cargo --remap-path-prefix=$HOME/.rustup=toolchain"
wasm-pack build examples/web-recipe-smoke --target web --out-dir ../../target/contrast-pkg --dev --no-opt -- --locked
node examples/web-recipe-smoke/check-dom-a11y.mjs
```

The runner writes `target/dom-a11y-probe/measurements.json`, including browser
version, raw control AX records with name sources/properties/IDs, DOM style/value
comparisons, trusted event log and negative controls. `status: pass`, two complete
scale cases and two rejected semantic controls are required. No absolute host
paths are needed in retained evidence. `CHROME_BIN` overrides the executable;
`CHROME_EXTRA_ARGS` supplies host launch arguments.

To package already generated bindings for an unrestricted host:

```sh
sh docs/reports/dom-a11y-204/prepare-host.sh
```

`target/dom-a11y-host.tar.gz` contains relative paths, the unchanged fixture/CSS,
generated JS/WASM, runner, README and SHA256SUMS. Extract into a fresh directory,
then run `shasum -a 256 -c SHA256SUMS` and
`node examples/web-recipe-smoke/check-dom-a11y.mjs` there. No Cargo/npm install
or repository checkout is needed for that execution. `--serve` is available for
manual inspection but supplies no automated AX result.

The prepared archive is about 2.9 MiB. Its digest is retained in
[`bundle.sha256`](bundle.sha256); [`host-SHA256SUMS`](host-SHA256SUMS) records
the seven content digests. Extraction, every checksum, all five allowlisted
loopback assets/MIME types and an unknown-route 404 were verified locally.
The bundler rejects embedded home/worktree paths; the remapped WASM passed that
guard. These artifact checks do not execute the browser assertions.

## Execution status

Full system Chrome 158.0.8127.108 passed the exact path-remapped bundle on an
unrestricted macOS host. Each scale recorded 42 accessibility snapshots and 121
trusted events. Both semantic negative controls removed the live invalid state
and were rejected, then passed again after restoration. The final bundle
checksums matched before and after the run. The [browser status](browser-status.json)
records the measured results and archive digest. The reproduction above writes
the full accessibility snapshots and event records to the local target directory.
The probe sends the Enter text payload required
for native Chromium button activation. This run covers browser AX output and
the measured controls; screen-reader announcements require a physical test.

The WASM source compiles with locked dependencies. wasm-pack's binding setup was
also sandbox-blocked at its temporary/cache directory, including escalation.
Bindings are generated separately using the matching official wasm-bindgen
0.2.130 [release CLI](https://github.com/wasm-bindgen/wasm-bindgen/releases/tag/0.2.130),
with source paths remapped for the host artifact. The final direct build was
`cargo build --locked -p web-recipe-smoke --target wasm32-unknown-unknown`
with the profile/remapping environment above, followed by
`wasm-bindgen --target web --out-dir target/contrast-pkg target/wasm32-unknown-unknown/debug/web_recipe_smoke.wasm`.

Native/compile validation is run sequentially by [`validate.sh`](validate.sh),
with two Cargo jobs, debug info off and incremental off. Logs are local under
`target/dom-a11y-probe/checks`; the final result is recorded below after the run.
The script separates workspace, the three backend-pinned showcases, default
Python, compatible per-crate all-feature suites, no-default WGPU, each C/bridge
backend, compile-only WGPU gpu-tests and WASM strict Clippy. It never unifies
primary backends or treats GPU compile-only work as hardware execution.
Optional Bevy/game embedding and interpreter-linked Python parity are outside
this DOM coverage change; their feature suites are not claimed here.

Validation: **68 commands passed; one optional GPU-feature strict Clippy command
failed**. [`validation.json`](validation.json) retains the compact per-command
results; [`validate.sh`](validate.sh) is the exact reproducible matrix.
Rust 1.100.1 / Clippy 0.1.100, macOS arm64; no concurrent heavy jobs.

| Scope (all Cargo commands locked) | Result |
| --- | --- |
| Workspace test/build/all-target strict Clippy, excluding three backend showcases and Python | Pass |
| Each showcase separately; default Python test/build/all-target strict Clippy | Pass |
| Core/runtime/text/web/console/vector2d/vector2d-wgpu per-crate all-feature test/build/strict Clippy | Pass |
| WGPU no-default test/build/strict Clippy | Pass |
| WGPU all-feature test compilation (`--no-run`) and build | Pass; GPU tests not executed |
| WGPU all-feature all-target strict Clippy | Existing-source failure: 4 library errors and 25 lib-test errors |
| Separate C web/console and bridge web/console/WGPU/WGPU+Slug/no-default test/build/strict Clippy | Pass |
| WASM default-DOM fixture, no-Slug WGPU, WebGPU web library and OpenType-shaping strict Clippy | Pass |
| Rust formatting, JS and shell syntax | Pass |

The optional GPU Clippy failure includes `dead_code` for
`build_ui_pipeline` / `build_image_pipeline` / `build_shadow_pipeline` and
`clippy::chunks_exact_to_as_chunks` in capture/GPU test sources (including
`app_contrast_tests.rs` and `app_plain_font_tests.rs`). Those files are byte-for-byte
unchanged by this patch. No warnings were suppressed and no unrelated source
was edited. The runner originally stopped there; the remaining named checks were
resumed with `VALIDATE_FROM=mikui-c-web-test`. The retained results include the
failure, not an all-green matrix. `validate.sh` now completes the matrix and exits
nonzero if any command fails; `VALIDATE_FROM` is available for a bounded resume.
