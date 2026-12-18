# Calendar native recipe (#583)

`mikui_graphics::components::calendar` projects the shared headless `Calendar`
through existing button and label recipes. The model stays host-owned. Its
regions contain dates and normal `ButtonRegions`; disabled days have no hit
rect. `CalendarControl::Day` follows the active date across month changes.
Bounds below 336×360 or non-finite bounds produce no paint or interaction.

This isolated example uses the existing `WgpuRendererRegistry` extension seam
and normal `WgpuApp`. The thin winit host owns keyboard, pointer, scale, resize
and focus. Tab/Shift+Tab traverse previous, day and next within this standalone
window; embedding hosts own their surrounding focus order. Enter/Space activate
on matching release without repeat. Pointer release outside the pressed target
cancels activation. Focus loss and unmount cancel pending input. Rebuild and use
fresh regions after model or viewport changes. The example suppresses its
regions below 376×400 logical viewport size; the helper supports smaller bounds.
The model defaults to 2024-01-31 with selectable dates 2024-01-15..=2024-03-03.

From the repository root:

```sh
export CARGO_TARGET_DIR="$PWD/target/calendar-583"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo run -p calendar-native --locked
HEADLESS=1 cargo run -p calendar-native --locked
cargo run -p calendar-native --locked -- --window-smoke
cargo run -p calendar-native --features acceptance --bin calendar-native-acceptance --locked
cargo run -p calendar-native --no-default-features --features acceptance --bin calendar-native-acceptance --locked
```

The explicit acceptance binary uses Metal on macOS, Vulkan elsewhere. It fails
if no adapter is available, renders the registered scene through the existing
capture renderer, reads PNG pixels back, and checks month changes, keyboard
focus, week navigation, selection, leap-day pointer input, range boundaries,
disabling and structural range repair. Input uses the same host adapter methods
as winit; it is not OS event injection. The default uses existing Slug chrome
and bitmap text; no-default-features checks triangulated chrome. Reports and
PNGs are local under `target/calendar-native-acceptance/`.

The terminal recipe lives independently in
[the Console crate](../../crates/console/examples/calendar.md). The owned DOM
recipe lives in [calendar-dom](../calendar-dom/README.md). Neither requires a
shared tree Calendar schema or changes to renderer input routing. Date Picker,
Dropdown (#597), DOM live updates (#296), native accessibility nodes and
assistive-technology acceptance remain separate work. See the
[local validation report](../../docs/reports/calendar-583/README.md).
