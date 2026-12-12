# Calendar DOM recipe (#583)

`mikui_web::calendar::WebCalendar` owns a named group, native table and buttons
backed by an existing headless `Calendar`. Keep the owner alive while mounted;
dropping it unregisters all listeners and detaches the region. All 42 cell
button nodes stay stable. Blank cells are hidden, and one day has tabindex 0.
Other days use tabindex -1. Days outside the range and unavailable month
controls use aria-disabled; model guards enforce it. Controls remain focusable
at boundaries. Arrow and week/page keys come only from day buttons; Tab,
modified keys and native Enter/Space activation keep browser behavior. Month
and host range changes recover day focus when a day owned focus. Control
activation retains control focus. English Monday-first headings and numeric
ISO dates do not rely on host locale. There is no live region or grid role.
These DOM/AX properties do not establish screen-reader interoperability.

From the repository root, with the WASM Rust target, wasm-pack, Node 22+ and
Chrome installed:

```sh
export CARGO_TARGET_DIR="$PWD/target/calendar-583"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
wasm-pack build examples/calendar-dom --target web --dev --out-dir ../../target/calendar-dom-pkg -- --locked
node examples/calendar-dom/check.mjs
```

If a matching `wasm-bindgen` is already available, the equivalent is:

```sh
cargo build -p calendar-dom --target wasm32-unknown-unknown --locked
wasm-bindgen "$CARGO_TARGET_DIR/wasm32-unknown-unknown/debug/calendar_dom.wasm" --target web --out-dir target/calendar-dom-pkg --out-name calendar_dom
```

`check.mjs` serves only this fixture over loopback and launches actual headless
Chrome with a temporary profile. `CHROME_BIN` and `CHROME_EXTRA_ARGS` override
the executable and flags. `--serve` prints a manual recipe URL. The check drives
trusted CDP pointer/keyboard input, checks month/week crossings and clamping,
Enter/Space selection, range repair, global disabled state, Tab/Shift+Tab,
numeric AX button names, and retained-DOM teardown with no stale listeners.
It fails on browser exceptions or Rust console errors. Screenshot and report
are local under `target/calendar-dom-browser/`.

This owned projection is independent of Dropdown (#597), shared DOM live
updates (#296), popup/Date Picker policy, the shared walker and WebGPU canvas.
Hosts must not mutate owned button/table contents or mounts externally.
[Local validation report](../../docs/reports/calendar-583/README.md).
