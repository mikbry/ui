# DOM Dropdown recipe under #597

This action menu mounts the shared
`mikui_core::headless::Dropdown` through `mikui_web::dropdown::WebDropdown`.
The root and its one open submenu share a #271 overlay entry. The shared
`OverlayBinding`, `OverlayStack` and `place_anchored` drive root dismissal,
focus-loss dismissal and anchored placement. Activation invokes the model's guarded
confirmation without borrowing the shared stack, then removes only that
mount's entry. A callback can destroy another mount or open another menu;
cleanup preserves the new menu's overlay and focus.

Use `Dropdown::builder().submenu(label, menu_list)` to add a root branch.
Each child `MenuList` owns its own actions and receives its local row indices
in `on_select`. The root callback receives root row indices. Opening a
branch runs neither callback. Choosing a leaf closes both levels and
returns focus to the root trigger if the owner survives and the callback
leaves focus inside the mount.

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
first enabled action. Up opens the last. Up/Down wrap and skip disabled
rows within the focused level. Right, Enter, Space or a pointer click on
a branch opens its submenu and focuses its first enabled row. Left or
Escape in the child returns focus to its parent item. Escape in the root
returns focus to the trigger. Tab/Shift+Tab dismiss both levels and let browser
traversal continue from the trigger. Outside pointer presses close before
native pointer focus runs; focus loss preserves the new focus destination.
Outside pointerdown and focusin are captured before descendant handlers can
stop propagation. Hit testing uses DOM ownership for both surfaces. Pointer
movement highlights rows in the active level. Clicking another branch
replaces the child. Window blur also dismisses. Empty/all-disabled menus focus
their menu container and cannot confirm. Disabled rows cannot acquire pointer
focus. Closed menus are hidden. The child menu follows its parent item in the
root menu, and each menu takes its accessible name from the item or button
that opens it. Branches expose `aria-haspopup`, `aria-expanded` and
`aria-controls`. [WAI-ARIA Menu and Menubar Pattern](https://www.w3.org/WAI/ARIA/apg/patterns/menubar/)

The popups use fixed viewport coordinates with #271 flipping and clamping.
The child prefers the right of its parent row. Resize and captured scroll
update placement. The fixture supplies styling, size limits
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

Run `--case=nested` for the nested DOM and accessibility checks with trusted
keyboard and pointer input. Run `--case=outside-press`,
`--case=focus-departure` or `--case=cross-mount` for independent flat-menu
regressions. The outside-press test uses a nonfocusable outside target
that stops pointerdown and prevents native focus; the second moves focus
without any outside pointer event and stops focusin. Cross-mount actions
destroy another mounted owner and synchronously activate another menu via
Enter, Space and pointer input. All cases run in the default full fixture.
The review regressions also run individually with `--case=stale-key-target`,
`--case=focus-peer`, `--case=callback-focus` and `--case=callback-drop`.

## Remaining scope on #597

This advances [#597](https://github.com/mikbry/ui/issues/597); it does not finish
its three-backend contract. Further work stays on that existing issue:

- Menubar and submenu projection in other backends.
- Native/WGPU and console Dropdown projections with actual host input and
  accessibility acceptance; existing flat lists/conformance harnesses alone
  do not establish these projections.
- Shared `NodeKind::Custom` schema and renderer/walker integration, full modal
  composition, dynamic rows, typeahead and manual screen-reader verification.
- Remaining Dialog and Toast backend work already tracked there. Tooltip
  shipped through #704 and interactive DOM Toast through #754.

This recipe adds no canvas worker #272 plumbing, #583 Sheet, or #296 live DOM
updates. No public tracker mutation is part of this local change.

## Verification of the original flat recipe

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
