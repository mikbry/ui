# Local validation

This follow-up to #787 used Rust/Clippy 1.100.1, Node 22.14.0, Python 3.14 and
full **Chrome for Testing 159.0.8154.59** on macOS/Apple Silicon. Cargo used
`--locked`, two jobs maximum, no incremental compilation and no dev/test/release
debug information. Native and WASM builds used separate, task-scoped caches
(`target/cargo-native` and `target/cargo-sheet`). No shared target was mutated.

[validation.json](validation.json) records the 79 Cargo commands and exit codes:
78 passed; the additional WGPU all-feature Clippy check reproduced #787's
unchanged failure. No lint allowances or unrelated GPU edits were made.

## Passing checks

- Full workspace tests, all-target build and strict all-target Clippy. The three
  backend-pinned showcases were excluded from aggregate feature unification,
  then each passed tests/build/strict Clippy separately. Native showcase's
  bitmap configuration passed separately too.
  Workspace tests passed 3,373 tests with 5 ignored and no failures.
- Workspace doctests and strict rustdoc; compatible all-feature tests and
  strict all-target Clippy for core, runtime, text, web, console, vector2d and
  vector2d-wgpu. WGPU bitmap tests/build/strict Clippy; WGPU all-feature test
  compilation. Vulkan/Lavapipe GPU tests were compiled, not run on this host.
- Separate C console/web tests; bridge no-default/console/web/wgpu/wgpu+slug
  tests; interpreter-linked Python tests/build/strict Clippy; gamepad opt-in
  game suite; atoms, text and vector-showcase slug/bitmap suites; host-embed-wgpu
  bitmap suite.
- WASM scene build/strict Clippy without default features; WASM web with WebGPU,
  sheet-dom and web-showcase builds/strict Clippy. Formatting and JavaScript
  syntax checks; hash-verifying pinned reference build; locked reference install.
- Full Chrome original and responsive four-edge semantic smoke, then eight
  paired viewport/theme/edge cases including live breakpoint resizes, native
  Enter/Space Close activation, modal AX, focus cycles/restoration, panel and
  body wheel behavior. Input records and screenshots are retained separately.

The full Chrome product, executable name/hash, revision and launch flags are in
[report.json](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/responsive/report.json). This is the complete Chrome application, not
`chrome-headless-shell`. The run used `--headless=new` with single-process and
in-process GPU operation, disabled vsync/frame-rate limiting/site isolation,
and the explicit `--inline-resources` mode. Actual HTML/CSS, reference bundle,
WASM and loader bytes run in the browser; only resource delivery changes to data
URLs. No synthetic keyboard/click events or scripted focus are used in paired
cases. Original semantic smoke retains its existing programmatic host setup
and focus probes alongside trusted interaction input.

Normal multiprocess Chrome startup failed at macOS Mach service registration,
including an escalated retry. Single-process loopback HTTP navigation timed out;
a data-document canary rendered and captured successfully. This limitation led
to the explicit hermetic delivery mode. It is not evidence for normal HTTP,
network behavior, clean multiprocess operation, browser WebGPU or screen-reader
speech. Chrome did not confirm process exit within the checker's cleanup
window; temporary profiles were retained locally after the close/kill attempts.

The installed system Chrome/npm paths were unreadable, including escalated
retries. Public Chrome for Testing and npm 10.9.2 distributions were prepared
under ignored `target/tools`. The already cached public wasm-bindgen 0.2.130
CLI matches the lockfile; `wasm-pack --mode no-install` used that executable.
No package lock or upstream reference archive was modified.

## Existing optional WGPU lint failure

`cargo clippy --locked -p mikui-wgpu --all-features --all-targets -- -D warnings`
reports the same existing dead-code and `chunks_exact_to_as_chunks` diagnostics
as #787. See [the complete log](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/responsive/wgpu-all-features-clippy.log). WGPU source is
identical to base `4feb8cfe`; the standard workspace and WGPU bitmap strict
Clippy commands pass. Fixing this optional GPU-feature baseline is outside the
owned DOM Sheet scope.
