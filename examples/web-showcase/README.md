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

## Data Table

Choose **Components → Data Table** and press Tab to reach the email filter.
The [Payments recipe](../shadcn-parity/README.md#data-table-recipe) supports
sorting, page selection and keyboard paging. Run the Chrome check from the
repository root after building the showcase.

```sh
node examples/dialog-dom/check.mjs --data-table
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

## Menubar browser check

The Menubar in the grouped showcase uses the default DOM renderer. The
Chrome check exercises roving focus, keyboard and pointer menu switching,
disabled commands, activation, dismissal, and Tab traversal. It also checks
that a click on a Toast control closes the menu and activates the control,
then Escape returns focus to the Toast trigger.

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
