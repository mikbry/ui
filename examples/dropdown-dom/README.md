# DOM Dropdown recipe under #597

This bounded, one-level action menu mounts the existing
`mikui_core::headless::Dropdown` through `mikui_web::dropdown::WebDropdown`.
The shared #271 `OverlayBinding`, `OverlayStack` and `place_anchored` own
keyboard navigation, Escape/Tab dismissal, outside/focus-loss predicates
and trigger-relative placement. Activation invokes the model's guarded
confirmation without borrowing the shared stack, then removes only that
mount's entry. A callback can destroy another mount or open another menu;
cleanup preserves the new menu's overlay and focus. Pointer highlight uses
the model's guarded `select_index`; disabled and invalid indices cannot
replace its highlight.
No flat `MenuList` projection changes are needed.

Create one `WebDropdownLayer` for the document and pass it to every independent
mount. Each owner creates its own native trigger button, menu and rows. The
layer holds weak mount references and a single set of document/window listeners.
Mounts retain the layer, so a temporary layer handle can be dropped safely.
Keep each menu owner alive while its `element()` is mounted. Dropping an owner
removes its entry, listeners and DOM; dropping the final owner/layer removes
all global listeners. Labels are plain text. The fixed model's callback may drop its owner; it must
not synchronously query or update it. Remount to change rows; hosts must not
externally mutate owned DOM or IDs.

Enter/Space use the native trigger button's click activation. Down opens the
first enabled action; Up opens the last. Up/Down in the menu wrap and skip
disabled actions. Enter/Space confirm exactly once and return focus. Escape
returns focus without confirming. Tab/Shift+Tab dismiss and let browser
traversal continue from the trigger. Outside pointer presses close before
native pointer focus runs; focus loss preserves the new focus destination.
Outside pointerdown and focusin are captured before descendant handlers can
stop propagation. Window blur also dismisses. Empty/all-disabled menus focus
their menu container and cannot confirm. Disabled rows cannot acquire pointer
focus. Closed menus are hidden from tab order and accessibility. The menu is named by its trigger;
rows expose `menuitem` and `aria-disabled`. No spoken screen-reader acceptance
is implied by browser accessibility-tree checks.

The popup uses fixed viewport coordinates with #271 flipping/clamping. Resize
and captured scroll update placement. The fixture supplies styling, size limits
and visible focus outlines; consumers should provide equivalent CSS and avoid
transformed/clipping ancestors that change fixed-position coordinates. This
recipe's layer manages its Dropdown mounts only; composing it with a modal or
another overlay system is additional integration work.

With Rust's WASM target, wasm-pack, Node 22+ and Chrome:

```sh
CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 wasm-pack build examples/dropdown-dom --target web --dev --out-dir ../../target/dropdown-dom-pkg -- --locked
node examples/dropdown-dom/check.mjs
```

The check serves only this fixture over loopback, launches actual headless
Chrome in a temporary profile, and drives trusted CDP keyboard/pointer events.
`CHROME_BIN` and `CHROME_EXTRA_ARGS` configure Chrome. Evidence is written to
`target/dropdown-dom-browser/report.json` and `dropdown.png`. The test covers
native trigger activation, wrap/disabled rows, confirmation counts, Escape,
Tab/Shift+Tab, outside press/focus loss, viewport-edge placement, scroll,
independent owners and stale-listener detection after unmount. `--serve` prints
a URL for manual use. Workspace validation is separate from browser acceptance.

Run `--case=outside-press`, `--case=focus-departure` or `--case=cross-mount`
for independent regressions. The first uses a nonfocusable outside target
that stops pointerdown and prevents native focus; the second moves focus
without any outside pointer event and stops focusin. Cross-mount actions
destroy another mounted owner and synchronously activate another menu via
Enter, Space and pointer input. All cases run in the default full fixture.

## Remaining scope on #597

This advances [#597](https://github.com/mikbry/ui/issues/597); it does not finish
its three-backend contract. Further work stays on that existing issue:

- Submenus and Menubar: nested trigger ownership, directional navigation,
  nested placement, dismissal order and focus recovery.
- Native/WGPU and console Dropdown projections with actual host input and
  accessibility acceptance; existing flat lists/conformance harnesses alone
  do not establish these projections.
- Shared `NodeKind::Custom` schema and renderer/walker integration, full modal
  composition, dynamic rows, typeahead and manual screen-reader verification.
- Remaining Dialog and Toast backend work already tracked there. Tooltip
  shipped through #704 and interactive DOM Toast through #754.

This recipe adds no canvas worker #272 plumbing, #583 Sheet, or #296 live DOM
updates. No public tracker mutation is part of this local change.

## Local verification

The macOS run passed locked full-workspace tests (including doctests), build
and strict all-target Clippy. Aggregate commands excluded `console-showcase`,
`web-showcase`, `native-showcase` and `mikui-py`; every excluded package passed
its own tests/build/strict Clippy. Web showcase WASM build/strict Clippy and
Python's embedded-interpreter feature tests also passed. Package-aware feature
tests covered core/runtime/text/web/console/vector crates, WGPU default and
no-default configurations, and the C/bridge backend combinations. WGPU's
all-features test binaries were compiled with `--no-run`. WGPU no-default strict
Clippy, default DOM and WebGPU WASM all-target strict Clippy, strict rustdoc for
the changed crates/recipe, formatting and whitespace checks passed. All Cargo
validation used two build jobs, debug info off and incremental compilation off.
The local WASM package used Cargo and the matching installed `wasm-bindgen`
0.2.130 after the host blocked wasm-pack's tool installation.

The dedicated browser gate passed in Chrome Headless Shell `159.0.8154.59`
with `--no-sandbox --single-process --in-process-gpu`. It recorded trusted
menu-row pointer events and keyboard input, DOM/AX state, correct action counts,
focus recovery, viewport flip/clamp/resize/scroll, independent mount removal,
self-unmounting actions, stale-listener detection and final global-listener
cleanup. No browser exception or Rust console error occurred. Normal
multiprocess Chrome startup was denied by this host's macOS Mach-port
permissions, including an escalated retry; this run establishes actual browser
acceptance in single-process mode. Generated browser and validation evidence
stays under the ignored `target/` directory.
