# Owned DOM Date Picker (#583)

`mikui_web::date_picker::WebDatePicker` owns a trigger, named nonmodal dialog,
`WebCalendar` and Clear button. `WebDatePickerLayer` supplies one dismissal
scope per document. Pass a shared `Rc<RefCell<OverlayStack>>` to the layer and
a unique `NodeId` to each owner. Keep owners alive while mounted. Drop removes
only that owner's entry, unregisters listeners and detaches its DOM; the last
layer owner also disconnects its observer and document/window listeners.

The caller supplies the initial Gregorian date and inclusive `CalendarRange`.
Opening focuses the selected date, or the last active date when empty. Native
Enter/Space button activation and ArrowDown open. Calendar retains all date
arithmetic, roving focus, month navigation, disabled bounds and callbacks.
Allowed selection or Clear dismisses and returns focus to a usable trigger.
Selecting the same date or clearing an empty value dismisses without another
value callback. Escape dismisses without changing the value. Outside primary
press and leaving the subtree dismiss without taking focus from the destination.
Tab/Shift+Tab remain browser-owned; there is no modal trap.

Descendant Escape consumption takes precedence. A window-capture snapshot of
the shared stack prevents an overlay removed by another handler from exposing
the picker to that same Escape/press. Only the current top picker handles the
event. Focus return is guarded against synchronous focus-loss dismissal of a
lower picker. Detached, moved, hidden, inert and disabled triggers are rejected;
an observer dismisses orphaned popups. A trigger made unusable during selection
is never a focus-return destination. Disabling closes, and re-enabling does not
open. Structural bounds updates still repair selection while disabled.

The DOM uses native table/buttons and ISO names with English Monday-first
headings. These DOM/AX checks do not establish screen-reader interoperability.
This bounded recipe has no text parsing, clock/time zone, form integration,
portal/SSR hydration, animation, or range/multiple selection. Hosts should use
the owner's methods instead of mutating its owned DOM.

From the repository root, with the WASM target, matching wasm-bindgen (0.2.130
for the current lockfile), Node 22+ and Chrome:

```sh
export CARGO_TARGET_DIR="$PWD/target/date-picker-583-build"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo build --locked -p date-picker-dom --target wasm32-unknown-unknown
wasm-bindgen "$CARGO_TARGET_DIR/wasm32-unknown-unknown/debug/date_picker_dom.wasm" --target web --out-dir target/date-picker-dom-pkg --out-name date_picker_dom
node examples/date-picker-dom/check.mjs
```

Alternatively, `wasm-pack build examples/date-picker-dom --target web --dev
--out-dir ../../target/date-picker-dom-pkg -- --locked` packages the same crate.
`check.mjs` serves only this fixture over loopback, uses bounded readiness/CDP
timeouts, launches Chrome with a temporary profile, and shuts down the browser,
socket and server on failure. `CHROME_BIN` and `CHROME_EXTRA_ARGS` override the
executable/flags; `--serve` prints a manual URL. All selections and keyboard
navigation in the interaction checks use trusted CDP input. Host API tests are
separate assertions in the same run. The report records browser/launch flags,
check groups and trusted events. Report and screenshot are local under
`target/date-picker-dom-browser/`.

Native WGPU and Console Date Picker projections are explicitly deferred.
Their reusable policy is `mikui_core::headless::DatePicker` composed with a
caller-owned `Calendar` and the existing shared `OverlayStack`. Dropdown
(#597), shared DOM reconciliation (#296), shared walkers and WGPU paths are
untouched. [Local validation and exact commands](../../docs/reports/date-picker-583/README.md).
