# mikui Web Showcase

Interactive demo of mikui components running in the browser via WebAssembly.

## Prerequisites

- Rust toolchain
- wasm-pack (will be installed automatically by build script)

## Build

```bash
./build.sh
```

## Run

After building, serve the files locally:

```bash
# Using Python
python3 -m http.server 8000

# Or using Node.js
npx serve .

# Or any other static file server
```

Then open http://localhost:8000 in your browser.

## Hover Card

Choose **Components → Hover Card** or open `#hover-card-preview`. Hover
over either profile or Tab to it. Move into the preview to keep it open.
Escape dismisses the preview while leaving keyboard focus in place.

After building the showcase, run the browser check from the repository root.

```sh
node examples/dialog-dom/check.mjs --hover-card
```

## Avatar

Choose **Components → Avatar**. The checkerboard image has the accessible
name **CN** and the second Avatar displays **JD**. After building, run
the Chrome check at 360 and 1024 pixels from the repository root.

```sh
node examples/dialog-dom/check.mjs --avatar
```

## Slider

Choose **Components → Slider** or open `/#slider-preview` and press Tab to focus the enabled range.
Drag the thumb or use arrows, Page Up, Page Down, Home and End. After building
the showcase, run the 360 × 240 Chrome check from the repository root.

```sh
node examples/dialog-dom/check.mjs --slider
```

## Native Select

Choose **Components → Native Select** or open `/#native-select-preview` directly.
Tab from the section heading to focus **Fruit**.

The [shared Native Select recipe](../shadcn-parity/README.md#native-select)
shows a required **Fruit** picker with two groups, a small **Delivery** picker
and a disabled **Region** picker. The prompt has an empty value. Type
`p` on the focused Fruit control to skip disabled Pear and select Plum.
After building the showcase, run the trusted Chrome check from the repository root.

```sh
node examples/dialog-dom/check.mjs --native-select
```

## Toggle and Toggle Group

Choose **Components → Toggle** or **Components → Toggle Group**. The direct
links are `#toggle-preview` and `#toggle-group-preview`. Use Tab to move
between groups and arrow keys or Home/End to move within a group.
Space or Enter changes the focused button. Pressing the selected alignment
again clears it. Formatting buttons can be combined.

After building the showcase, run the trusted Chrome check from the repository root.

```sh
node examples/dialog-dom/check.mjs --toggles
```

## Chart

Choose **Components → Chart**, then press Tab to focus the first chart.
Hover or click a month, or use the arrow keys, Home and End. The readout
below the plot announces the active month and values. The table follows
the plot in the same category and series order.

After building the showcase, run the Chrome check from the repository root.

```sh
node examples/dialog-dom/check.mjs --chart
```
## Popover

Open the Popover card or visit [the direct preview](http://localhost:8000/?popover).
From the repository root, run `node examples/dialog-dom/check.mjs --popover`
after building the showcase. The check uses Chrome and Node 22+ to exercise
both routes, keyboard focus, edits, nested dismissal and narrow placement.

## Context Menu

Choose **Components → Context Menu**. Right-click **Document** to open at
the pointer, or focus it and press Shift+F10 or the Menu key to open below
the trigger. Copy and Duplicate log their original command indices.
After building, run the Chrome input and placement check from the repository root.

```sh
node examples/dialog-dom/check.mjs --context-menu
```

## Spinner

The **Feedback** card on the main showcase page shows the default loading
status and a muted “Saving changes” indicator. The Chrome check opens this
grouped page. The `--spinner` flag selects the check, and the standalone
`cargo run -p components -- spinner` preview opens a native window.

After building the showcase, run the check from the repository root. It
checks the accessibility tree, compares rendered frames, switches the
system motion preference and verifies that hiding or removing the
indicators cancels both animations while indeterminate Progress keeps running.

```sh
node examples/web-showcase/check-resizable.mjs --spinner
```

## Kbd

Choose **Components → Kbd** or open [the direct preview](http://localhost:8000/#kbd-preview)
to see a single key and two chords. Tab skips
the keycaps. After building, run the keyboard and geometry check at 360 and
1024 px from the repository root.

```sh
node examples/dialog-dom/check.mjs --kbd
```

## Item

Choose **Components → Item** and press Tab to reach **Open**. The
[shared recipe](../shadcn-parity/README.md#item-recipe) displays the
last action and a running count. After building the showcase, check
keyboard and pointer input, list semantics and responsive layout in Chrome.

```sh
node examples/dialog-dom/check.mjs --item
```

## Field

Choose **Components → Field** or visit `#field-preview`. Click a label
to focus its text input, textarea or select, or to toggle the checkbox.
Tab skips the disabled plan and stops once on the Visibility radio group.
Use the arrow keys to change the selected option.
The [Profile recipe](../shadcn-parity/README.md#field-recipe) shows a
responsive label, help text and multiple errors. After building, run the
Chrome check from the repository root.

```sh
node examples/dialog-dom/check.mjs --field
```

## Typography

Choose **Components → Typography** or open [the direct preview](http://localhost:8000/#typography-preview)
to read the [shared typography examples](../shadcn-parity/README.md#typography-recipes).
After building the showcase, run the keyboard, HTML, accessibility and narrow
layout checks from the repository root with Node 22+ and Chrome.

```sh
node examples/dialog-dom/check.mjs --typography
```

## Data Table

Choose **Components → Data Table** and press Tab to reach the email filter.
The [Payments recipe](../shadcn-parity/README.md#data-table-recipe) supports
sorting, page selection and keyboard paging. The Chrome check also verifies
that clicking the page checkbox at a narrow width moves focus to the table
without committing the Combobox draft. Run it from the repository root
after building the showcase.

```sh
node examples/dialog-dom/check.mjs --data-table
```

## Combobox

The **Text Field** section includes a searchable **Project framework**
Combobox. Click the field or press an arrow key to open it. Type to filter,
use the arrow keys to browse enabled matches, and press Enter or click a
match to select it. Escape, Tab, and outside clicks dismiss the list.
Reopening restores the filter. The closed field normally shows the committed
choice. Inside a [Dialog](../dialog-dom/README.md), the first backdrop press
closes the list and keeps the focused field's filter intact until blur.
A second backdrop press closes the Dialog.

The DOM integration tests use a browser and the ordinary renderer.

```sh
wasm-pack test --headless --chrome crates/web --locked --test combobox_dom
```

After building the showcase, run the closed shadow root regression from the
repository root with Node 22+ and Chrome. It checks focus and dismissal when
an earlier host listener stops propagation. It covers toolbar siblings,
input and option presses, fractional padding edges, nested closed roots,
synthetic presses during host capture, and temporary listener cleanup.

```sh
node examples/dialog-dom/check.mjs --combobox
```

## Button Group

The Button Group card shows horizontal and vertical actions plus a split
action with a decorative separator. Each enabled button logs its own action.
After building, run the trusted Chrome check from the repository root with
Node 22+ to verify connected edges, focus order, disabled behavior and handlers
at 1200 px and 360 px.

```sh
node examples/web-showcase/check-resizable.mjs --button-group
```

## Sidebar browser check

The grouped showcase includes a left workspace Sidebar and a right project
Sidebar. After building the showcase, run the trusted keyboard and pointer
probe from the repository root with Node 22+ and Chrome.

```sh
node examples/dialog-dom/check.mjs --sidebar
```

Set `CHROME_BIN` to use a different Chromium executable. See the
[Sidebar API](../../docs/sidebar.md) for the mounting and layout contract.

## Development

The showcase demonstrates:
- Headless component architecture
- Web rendering via DOM manipulation
- State management
- Event handling
- Tailwind-like styling system

## Conversation

The Conversation card shows both message alignments, seven bubble variants,
reaction badges, timeline markers and five attachment states. The Route.pdf
trigger and Save button log distinct events. Retry is disabled. The demo
performs no file or network operations. Use Tab to move between controls
and scroll the attachment strip horizontally at narrow widths.

The Chrome check exercises both actions, keyboard focus and Combobox draft
dismissal at 1200 and 360 CSS pixels. It checks nested Message styles,
long attachment titles and wrapped vertical actions with and without media.
The 360 px run covers both text directions. Run it from the repository root
after building the showcase.

```sh
node examples/web-showcase/check-resizable.mjs --conversation
```

## Progress

The Progress card shows a 60% upload, an indeterminate task and a disabled
download. Use `Progress::new("Upload").max(5.0).value(3.0)` for a named
determinate bar. Omit the value for unknown progress. Finite values are
clamped to the range. A non-finite value clears the amount and an invalid
maximum falls back to 100. Only enabled, indeterminate bars animate, and
only when the browser reports no reduced-motion preference.

After building the showcase, use Node 22+ and Chrome to check native semantics,
paint, keyboard and pointer input, and motion preferences.

```sh
node examples/web-showcase/check-resizable.mjs --progress
```

## Toast notifications

The **Toast notifications** group demonstrates a persistent message and
a three-second confirmation. Choose the top or bottom right corner.
Changing corners or closing the group disposes the stack. Reopening starts
with an empty log. See the [DOM viewport API](../../crates/web/README.md#retained-toast-viewport-597).

After building the showcase, run the shared Chrome harness from the
repository root with Node 22+ and Chrome installed.

```sh
node examples/web-showcase/check-resizable.mjs --toast
```

The check uses trusted keyboard and mouse input, inspects the Chrome
accessibility tree, and checks both corners under a transformed ancestor.
It tracks full and partial timeouts through reentrant expiry and teardown.
It does not verify spoken output from a screen reader.

## Resizable panels

The showcase's **Resizable panels** section mounts side-by-side and stacked
splits. Collapsing the section drops both owners. Reopening it starts a fresh
preview. See the [Resizable contract](../../docs/resizable.md) for sizing and
interaction details.

After building the showcase, run the regression from the repository root with
Node 22+ and Chrome installed.

```sh
node examples/web-showcase/check-resizable.mjs
```

Set `CHROME_BIN` to choose a Chrome binary. The regression loads the normal
showcase page and uses Chrome DevTools input events for keyboard, mouse, and
touch interactions.

## Direction browser check

The Direction card compares the same order in two reading directions.
Open it in the grouped showcase or append `?component=direction` to the URL
to see just the card. The Chrome check exercises both routes.
The invoice number stays on the left. In the RTL order, Tab reaches Edit
order on the right before Confirm on the left. After building the showcase,
run the Chrome check from the repository root with Node 22+.

```sh
node examples/dialog-dom/check.mjs --direction
```

## Menubar browser check

The Menubar in the grouped showcase uses the default DOM renderer. The
Chrome check exercises roving focus, keyboard and pointer menu switching,
disabled commands, activation, dismissal, and Tab traversal. It also checks
that opening the Menubar dismisses the Combobox without committing its
highlighted option and that returning focus to the field closes the menu.

Pressing Minimise on a Toast closes either popup before focus moves to
the button. Escape then returns focus to the Toast trigger. The check
also moves a running Toast viewport into a closed shadow root and verifies
that expiry leaves the Combobox focused with its draft filter intact.

```sh
node examples/dialog-dom/check.mjs --menubar
```

## Navigation Menu

The Navigation Menu section includes desktop and compact layouts and a separate
RTL menu. After building the showcase, run the trusted Chrome probe from the
repository root with Node 22+ and Chrome.

```sh
node examples/dialog-dom/check.mjs --navigation-menu
```

See the [Navigation Menu contract](../../docs/navigation-menu.md) for the public API.

## Input Group

Choose **Components → Input Group** or open `/#project-name` to focus the
project name field. The examples follow the Text Field section and show
inline add-ons, a multiline draft with stacked add-ons, and a disabled
editor and action.
After building the showcase, run the Chrome check from the repository root.

```sh
node examples/dialog-dom/check.mjs --input-group
```

The check uses trusted pointer and keyboard input, IME composition and the
browser accessibility tree. It checks placement at desktop and narrow widths,
independent action delivery, disabled controls and selection preservation.
