# Mik/ui by Miklabs

*A modern, cross-platform UI toolkit for Rust, C, C++ & Python. Inspired by [shadcn/ui](https://ui.shadcn.com), [React Native](https://reactnative.dev), and [NativeWind](https://www.nativewind.dev).*

✨ Declarative • 🎨 Tailwind-style utilities • 🖼 Themeable • 🌍 Cross-platform • 🔧 Multi-language • ⚖️ MIT/Apache

---

## 🎯 Goal

mikui's goal is the shadcn/ui component catalogue in Rust, on one shared
contract (`mikui-core` + `mikui-runtime`), rendered by every back end.

**A component is done when it exists in the shared contract and all three
back ends — `mikui-graphics`, `mikui-web`, and `mikui-console` — render it.**

Test for whether a feature belongs in mikui, in order:

1. Is it in the shadcn/ui catalogue, or a primitive those components need
   (layout, styling, focus, layering, text, state)?
2. Can it be expressed in the shared contract and rendered by every back end?
3. Does it carry meaning from a specific host's domain (a heading, a world
   position, a game state)?

**Yes, yes, no** → it belongs in mikui.
**Yes on question 3** → it belongs in the host, or in a separate,
host-flavored crate (e.g. `mikui-hud`) built from mikui primitives — not in
`mikui-core`, `mikui-graphics`, `mikui-web`, or `mikui-console`.

See [ADR 0013](/docs/architecture/0013-mkui-goal-and-three-backend-bar.md)
for the full decision and its consequences.

---

## 🚀 Quick Example

### Rust

```sh
cargo add mikui
```

From 0.11.0 on, that is all a native window needs: the default features are
`wgpu` and `slug`. Version 0.11.0 is not on crates.io yet; until it is, run the
examples from a checkout.

For a web page or a terminal program, turn the defaults off and name the one
renderer in `Cargo.toml`:

```toml
# a web page (wasm32)
mikui = { version = "0.11", default-features = false, features = ["web"] }
# or a terminal program
mikui = { version = "0.11", default-features = false, features = ["console"] }
```

Cargo adds up the features of every crate in a program, so `web` and `console`
each win over `wgpu`, and a library that uses the defaults does not break your
application. `web` with `console` is a compile error.

```rust
use mikui::prelude::*;

fn main() -> Result<(), MikuiError> {
    mikui::run(Text::new("Hello World!"))
}
```

Or build it step by step:

```rust
use mikui::prelude::*;

fn main() -> Result<(), MikuiError> {
    Application::new()?
        .window(
            Window::new().title("Hello").child(
                View::new()
                    .class("flex-1 items-center justify-center")
                    .child(Text::new("Hello World!").class("text-xl font-bold"))
                    .child(
                        Button::new("Press me")
                            .variant(ButtonVariant::Primary)
                            .on_press(|| println!("Button pressed!")),
                    ),
            ),
        )
        .run()
}
```

On macOS both programs open the AppKit window. To open the winit window instead,
turn on the `macos-winit` feature of `mikui` and set `MIKUI_APPKIT=winit`.

From a checkout, run it in a terminal with `cargo run -p mikui --no-default-features --features console --example hello`.

### C++

```cpp
#include "mikui.hpp"

int main() {
    try {
        auto app = mikui::createApp();
        auto root = app->root();
        auto container = app->viewChild(root, "flex-1 items-center justify-center");
        app->textChild(container, "Hello World!",
                       mikui::TextVariant::Heading1, "text-xl font-bold");
        app->buttonChild(container, "Press me", mikui::ButtonVariant::Primary);
        app->runConsole();
    } catch (const mikui::MikuiException& e) {
        std::cerr << "Error: " << e.what() << std::endl;
        return 1;
    }
    return 0;
}
```

### C

```c
#include "mikui.h"

int main() {
    MikuiApp* app = mikui_app_new();
    if (!app) return 1;

    MikuiNodeId root = mikui_app_root(app);
    MikuiNodeId container = mikui_app_view_child(app, root,
                                               "flex-1 items-center justify-center");
    mikui_app_text_child(app, container, "Hello World!",
                        MIKUI_TEXT_HEADING_1, "text-xl font-bold");
    mikui_app_button_child(app, container, "Press me", MIKUI_BUTTON_PRIMARY, "",
                          (MikuiActionId){UINT32_MAX, UINT32_MAX});

    MikuiResult result = mikui_app_run_console(app);
    mikui_app_free(app);

    return result.code == MIKUI_SUCCESS ? 0 : 1;
}
```

### Python

```python
import mikui

def main():
    try:
        app = mikui.App()
        root = app.root()
        container = app.view_child(root, "flex-1 items-center justify-center")
        app.text_child(container, "Hello World!",
                       mikui.TEXT_HEADING_1, "text-xl font-bold")
        app.button_child(container, "Press me", mikui.BUTTON_PRIMARY)
        app.run_console()
    except Exception as e:
        print(f"Error: {e}")
        return 1
    return 0

if __name__ == "__main__":
    exit(main())
```

---

## 🎨 Styling with Utility Classes

Mik/ui uses a **Tailwind-like utility system** for layout, spacing, colors, and typography.

Examples:

* `flex-1`, `items-center`, `justify-between`
* `p-4`, `mt-2`, `gap-3`
* `rounded-lg`, `bg-surface`, `text-primary`

Variants work like shadcn’s **cva**:

```yaml
button:
  base: "inline-flex items-center justify-center rounded-lg transition"
  variants:
    intent:
      primary: "bg-primary text-primary-foreground hover:bg-primary/80"
      outline: "border border-input hover:bg-muted"
    size:
      sm: "h-8 px-3 text-sm"
      md: "h-10 px-4 text-base"
      lg: "h-12 px-6 text-lg"
  default:
    intent: "primary"
    size: "md"
```

---

## 🧭 Crate Layout

mikui is organized around a single contract crate that every backend consumes.
Backend-specific code never leaks into the contract.

Crate directories omit the `mikui-` prefix (for example, `mikui-core` lives in
`crates/core`); the `mikui` bridge crate lives in `crates/mikui`. Cargo package names, Rust
imports, and `cargo -p mikui-…` commands keep their existing names.

| Crate         | Responsibility                                                                                                                  | Maturity                                                      |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| `mikui-core`   | Shared contract: component model, headless logic, theme / layout / input / style / error. Zero backend deps.                    | Stable                                                        |
| `mikui-style`  | Shared color-token catalog: shadcn-sourced oklch spec data + refinement-based overrides, sitting between `mikui-core`'s abstract `ThemeMode`/`ColorTheme` and each color-capable backend's own resolve step. Zero deps. | Experimental (#548) |
| `mikui-text`   | Text-system trait + from-scratch bitmap prototype. No external text-stack deps (no cosmic-text / swash / freetype / fontdue).   | Experimental (bitmap prototype, trait stable)                 |
| `mikui-graphics`   | WGPU scene primitives + declarative builders + `winit` `ApplicationHandler` shell. Backs the HUD-style 2D pipeline.             | Experimental (shipping; declarative `AppTree` bridge per ADR 0006) |
| `mikui-web`    | Web/WASM backend. Translates the shared component tree into DOM via `web-sys`.                                                  | Stable                                                        |
| `mikui-console`| Terminal backend. Translates the shared component tree into `crossterm` output.                                                 | Stable                                                        |
| `mikui`        | Bridge crate. Re-exports the backend chosen by Cargo features and presents `Application` and `Window`.                          | Stable                                                        |
| `mikui-runtime`| Portable application-tree substrate (`AppTree`, `NodeId`, `ActionId`, class parser, JSON snapshots). Every binding builds into this same arena. | Stable (Sprint 4) |
| `mikui-vector` | Backend-neutral 2D path model + deterministic Slug glyph curve/band encoder (font-units, y-up). No GPU deps. | Stable (Sprint 7) |
| `mikui-vector2d-wgpu` | WGPU adapter for `mikui-vector`'s Slug encoder — packs blobs into GPU buffers + single-horizontal-ray WGSL coverage pipeline. Behind `slug` feature (default off in `mikui-graphics`). | Stable (Sprint 7) |
| `mikui-svg` | Sanitized-subset SVG parser + `mikui-vector` lowering, for host-supplied vector art (icons, portraits). `roxmltree` for XML; hand-written value parsers (numbers, path data, transforms, color) — no `svgtypes`/`usvg`. | Experimental (#201) |
| `mikui-c`      | C/C++ FFI bindings — handle-based nested API over `mikui-runtime`'s `AppTree`. CI builds + clippy gates active.                  | Stable (Sprint 4)                                             |
| `mikui-native` | Native OS menu bar + tray icon, macOS first: hand-written Objective-C FFI (`objc_msgSend`, manual class/selector lookup, manual retain/release) — zero external dependencies, not `muda`/`tray-icon`/`objc2`. Documented no-ops off macOS. | Experimental (#555) |
| `mikui-py`     | Python bindings via PyO3 0.29.0. Handle-based nested API. Builds + tests on Python 3.9–3.14.                                    | Stable (Sprint 4)                                            |

Applications depend on `mikui`; the other crates are internal parts of it.
[The public names](/docs/public-names.md) lists what `mikui` exports, and which
names 0.11.x keeps.

### What lives in `mikui-core`

- `components` — the renderable tree: `Component`, `View`, `Text`, `Button`.
- `headless` — pure-logic components (state, events, a11y traits) shared
  by every backend.
- `theme` — `Theme`, `ThemeMode`, `ColorTheme` (no platform colors).
- `layout` — `Layout`, `FlexDirection`, `Justify`, `Align`, `Edges`.
- `input` — `InputEvent`, `Key`, `PointerButton` (backend-neutral events).
- `style`, `event`, `state`, `error` — supporting contracts.

[Text input](/docs/text-input.md) lists what works on each platform for input
methods, writes by tools, whole-character deletion and change announcements.

The [generic Dialog lifecycle](/docs/dialog.md) defines shared modal transitions
and focus restoration for DOM, Console, and native WGPU hosts.

### What does **not** live in `mikui-core`

- DOM construction, `web-sys` / `wasm-bindgen` types → `mikui-web`.
- Terminal styles, crossterm types → `mikui-console`.
- WGPU pipelines, scene transforms, winit shell → `mikui-graphics`.
- Text layout / rasterization → `mikui-text`.

### Adding a new backend

A new backend is any crate that:

1. Depends on `mikui-core` (and only `mikui-core` from the contract side).
2. Consumes `mikui_core::components::Component` trees via `Any` downcasting.
3. Maps `theme::Theme` and `layout::Layout` values to its native styling.
4. Normalizes its native events into `mikui_core::input::InputEvent`.

If a contract change is needed (e.g. a new component type), it goes in
`mikui-core` so every backend keeps consuming the same model.

---

## 📐 Architecture

The load-bearing architectural decisions behind the workspace shape above
are documented as ADRs (Architecture Decision Records) under
[`docs/architecture/`](/docs/architecture/README.md):

- [ADR 0001 — `mikui-core` as the contract crate](/docs/architecture/0001-mkui-core-as-contract-crate.md)
- [ADR 0002 — mikui owns the text pipeline](/docs/architecture/0002-mkui-text-own-the-stack.md)
- [ADR 0003 — `mikui-web` registry-based extension](/docs/architecture/0003-mkui-web-registry-based-extension.md)
- [ADR 0004 — `mikui-graphics` 2D HUD pipeline port](/docs/architecture/0004-mkui-wgpu-2d-hud-pipeline-port.md)
- [ADR 0005 — `mikui-runtime` as the portable AppTree substrate](/docs/architecture/0005-mkui-runtime-portable-substrate.md)
- [ADR 0006 — `mikui-graphics` declarative bridge over `mikui-runtime::AppTree`](/docs/architecture/0006-wgpu-declarative-bridge.md)
- [ADR 0007 — GPU resource ownership for wgpu text and `mikui-vector2d`](/docs/architecture/0007-gpu-resource-ownership-text-vector2d.md)

New contributors and reviewers should start with the
[ADR index](/docs/architecture/README.md) for the format conventions and
one-sentence summaries. Read [CONTRIBUTING.md](/CONTRIBUTING.md) before opening
a pull request.

Design directions that are real but not yet decided or scheduled live as
proposals under [`docs/proposals/`](/docs/proposals/README.md) instead —
e.g. [Proposal 0001 — RSX-style proc-macro](/docs/proposals/0001-rsx-proc-macro.md).

### Threading model

**mikui is single-threaded by design.** The component tree (`AppTree`) and the
`ActionRegistry` must be built, mutated, and driven from a **single thread** —
they are intentionally `!Send + !Sync`. Actions are stored as
`Rc<RefCell<…>>`, so the tree and its callbacks never cross a thread boundary.
This is a deliberate invariant, not an oversight: adding `Send + Sync` bounds
prematurely would force every binding (Rust, C, Python) to thread those bounds
through closures that never actually cross threads.

Where the boundary sits:

- **The host may be multithreaded.** Your application can run any number of
  threads for I/O, compute, or networking.
- **mikui's tree must be driven from one thread.** All `AppTree` /
  `ActionRegistry` access — construction, mutation, event dispatch, and the
  `mikui-graphics` render walk — has to happen on that one owning thread (typically
  the main / UI thread). Marshal data from worker threads back to the UI
  thread before touching the tree.
- **Errors stay local too.** `MikuiError` is `Send + Sync` on native targets so
  results can flow across spawned tasks, but the WASM `JsValue` variant is
  `!Send + !Sync` because errors there are local to the single-threaded WASM
  context.

A future host (Python, C, …) wanting to drive UI from a non-main thread should
treat this as a hard constraint today. The design rationale lives in
[ADR 0005](/docs/architecture/0005-mkui-runtime-portable-substrate.md) (the
`ActionRegistry` single-threaded decision) and
[ADR 0006](/docs/architecture/0006-wgpu-declarative-bridge.md) (the declarative
bridge over `AppTree`). Cross-thread support is explicitly out of scope until a
real multithreaded runtime exists.

---

## 🌍 Target Platforms & Languages

### Platforms
* **Desktop**: Windows, macOS, Linux ✅
* **Console**: Terminal UIs with crossterm ✅
* **Web**: via WebAssembly ✅
* **Native WGPU**: HUD-style 2D scene pipeline + `winit` `ApplicationHandler` shell shipped in `mikui-graphics`. Bitmap-text fallback is the current default; richer text rendering is on the roadmap, tracked in project issues.
* **Mobile**: iOS, iPadOS, Android 🚧 (in progress: [an application opens in the iPhone Simulator](/docs/ios.md))

### Language Support
* **Rust**: Native support with full ergonomic API ✅
* **C**: FFI bindings — handle-based nested API on the `mikui-runtime` substrate; CI build + clippy gates active ✅
* **C++**: Modern C++17 wrapper (RAII + exceptions) over the C handle API ✅
* **Python**: PyO3 0.29.0 bindings — handle-based API on the same substrate; builds + tests on Python 3.9–3.14 ✅
* **JavaScript/TypeScript**: WASM bindings 🚧 (planned)

---

## 📊 Comparison

Both sides are complete, compilable programs — real `#include`s and a real
`main()`, nothing assumed or trimmed:

### Qt

```cpp
#include <QApplication>
#include <QWidget>
#include <QPushButton>
#include <QDebug>

int main(int argc, char *argv[]) {
    QApplication app(argc, argv);
    QWidget window;
    QPushButton *button = new QPushButton("Click me", &window);
    QObject::connect(button, &QPushButton::clicked, []() { qDebug() << "Clicked!"; });
    window.show();
    return app.exec();
}
```

### Mik/ui

```cpp
#include "mikui.hpp"
#include <iostream>

int main() {
    try {
        auto app = mikui::createApp();
        auto on_click = app->registerCallback([]() { std::cout << "Clicked!\n"; });
        app->buttonChild(app->root(), "Click me",
                         mikui::ButtonVariant::Primary, "px-4 py-2 rounded-lg",
                         on_click);
        app->runConsole();
    } catch (const mikui::MikuiException& e) {
        std::cerr << "Error: " << e.what() << std::endl;
        return 1;
    }
    return 0;
}
```

✅ Declarative parent-child wiring and utility-class styling (`px-4 py-2 rounded-lg`)
in one call — no separate widget-reparenting or `show()` step. Qt keeps this
particular example lean since `connect()` accepts a plain lambda; the
QObject-derived-class + moc boilerplate only shows up once you need a
*custom* signal, not for consuming existing ones. This snapshot isn't
claiming fewer lines, just an honest side-by-side.

---

## 🎮 Try the Showcases

Experience Mik/ui across different platforms and languages:

### Rust Showcases

**Component catalogue** — browse grouped native previews or open one directly.

```bash
cargo run -p components -- button
cargo run -p components -- button-group
cargo run -p components -- field
cargo run -p components -- toggle
cargo run -p components -- toggle-group
cargo run -p components -- context-menu
cargo run -p components -- menubar
cargo run -p components -- native-select
cargo run -p components -- input-group
cargo run -p components -- popover
cargo run -p components -- empty
cargo run -p components -- direction
cargo run -p components -- progress
cargo run -p components -- slider
cargo run -p components -- conversation
cargo run -p components -- resizable
cargo run -p components -- data-table
cargo run -p components -- chart
cargo run -p components -- kbd
cargo run -p components -- item
cargo run -p components -- hover-card
cargo run -p components -- typography
cargo run -p components -- spinner
cargo run -p components -- toast
cargo run -p components -- --list
cargo run -p components -- --check button
cargo run -p components -- --check combobox
```

Select a component in the sidebar to switch the preview. The sidebar moves
above the preview below 640 logical pixels, or below 768 for Item. Both panes
scroll independently. Use `--check` to validate a selection without a window or
GPU. The catalogue uses the shared shadcn parity recipes.
For **Actions → Context Menu**, right-click **Document** or focus it and
press Shift+F10. Use the arrow keys to skip disabled commands.
[Layout → Direction](/examples/shadcn-parity/README.md#direction) compares
LTR and RTL orders with a nested LTR invoice and focusable actions.

Choose **Inputs → Field** for the [Profile recipe](/examples/shadcn-parity/README.md#field-recipe).
The same controls appear under **Components → Field** in the browser and in
the Console showcase's **Field** card. Edit the multiline bio, choose a
language, change visibility and toggle the weekly digest.


The [Popover example](/docs/popover.md) includes an editable width, a checkbox,
and a nested height panel in the native, DOM, and Console catalogues.

On macOS the grouped catalogue and direct previews open in the owned AppKit
window with the native accessibility bridge. Set `MIKUI_APPKIT=0` (or
`winit`) for the winit compatibility loop. Scroll the sidebar to
**Data display → Typography**, or open it directly with the second command.

```sh
cargo run --locked -p components
cargo run --locked -p components -- typography
cargo run --locked -p components -- combobox
cargo run --locked -p components -- slider
MIKUI_APPKIT=winit cargo run --locked -p components   # compatibility loop
MIKUI_APPKIT=smoke cargo run --locked -p components -- button   # foreground AX proof
```

The AppKit host supports sidebar clicks, Tab and Enter or Space, scrolling
and native accessibility actions. In Combobox, type to filter, move with
Up or Down, confirm with Enter, or dismiss with Escape. Marked text stays
in the editor until committed. Tab to the enabled Slider and hold an arrow
key to change its value. AppKit exposes each visible Slider’s bounds, range,
current value and focus. The enabled Slider accepts AX focus requests.
`--window-smoke` and `HEADLESS` stay on winit.
See the [Typography checks](/examples/shadcn-parity/README.md#typography-recipes)
for the foreground macOS tests.

Open **Data display → Chart** for grouped bars, signed bars, lines and an
area chart. Hover over the plot or focus it with Tab and use the arrow keys
to inspect a month. Home and End select the first and last months. Each
[chart preview](/examples/shadcn-parity/README.md#chart) includes a data table.

**Native Showcase** — run `cargo run -p native-showcase --locked` to try
the responsive WGPU Sidebar.
At 768 logical pixels and wider, the sidebar expands and collapses in the page
layout. Below 768, it opens as a modal drawer. Use the sidebar button or Ctrl+B / Command+B
while focus is inside the showcase. Escape, the close button, and a click on
the backdrop dismiss the drawer and return focus to the sidebar button.

**Console Showcase** - Terminal UI with crossterm

Under **Data display**, choose **Data Table**, [**Kbd**](/examples/shadcn-parity/README.md#kbd-recipe),
[**Item**](/examples/shadcn-parity/README.md#item-recipe), [**Hover Card**](/examples/shadcn-parity/README.md#hover-card-recipe) or
[**Typography**](/examples/shadcn-parity/README.md#typography-recipes) and press Enter. In Hover Card, Up, Down and Tab switch profiles.
Press Esc to return to the showcase. Each preview also has a shortcut.
The **Context Menu** preview accepts a secondary click, Shift+F10 or
the Menu key when the terminal forwards those events. Enter also opens it.

Under **Actions**, choose **Toggle** or **Toggle Group**. Move down past
Typography to try [**Native Select**](/examples/console-showcase/README.md#native-select).
The **Feedback** card shows both [Spinner](/examples/shadcn-parity/README.md#spinner)
labels. Use `--spinner` to view them on their own.
Page down to **Inputs → Slider** or open `--slider` directly.
Use Left and Right to adjust the enabled slider.

Chart follows Conversation in the grouped view. Use Page Down to reach it
on short terminals. Up and Down move between charts. Left and Right
move the brackets along the sparkline and update the exact values.

```bash
cargo run -p console-showcase --bin console-showcase
cargo run -p console-showcase --bin console-showcase -- --data-table
cargo run -p console-showcase --bin console-showcase -- --input-group
cargo run -p console-showcase --bin console-showcase -- --conversation
cargo run -p console-showcase --bin console-showcase -- --chart
cargo run -p console-showcase --bin console-showcase -- --kbd
cargo run -p console-showcase --bin console-showcase -- --item
cargo run -p console-showcase --bin console-showcase -- --field
cargo run -p console-showcase --bin console-showcase -- --hover-card
cargo run -p console-showcase --bin console-showcase -- --native-select
cargo run -p console-showcase --bin console-showcase -- --typography
cargo run -p console-showcase --bin console-showcase -- --toggle
cargo run -p console-showcase --bin console-showcase -- --toggle-group
cargo run -p console-showcase --bin console-showcase -- --context-menu
cargo run -p console-showcase --bin console-showcase -- --spinner
cargo run -p console-showcase --bin console-showcase -- --direction
# Navigate: ↑↓←→  |  Interact: Space/Enter  |  Quit: q/Esc
```

**Web Showcase** - WebAssembly in browser

The [web showcase](/examples/web-showcase/README.md) lists Data Table, Kbd, Item, [Field](/examples/web-showcase/README.md#field), Toggle, Toggle Group,
Native Select, [Hover Card](/examples/shadcn-parity/README.md#hover-card-recipe), Input Group, Context Menu and
Typography under **Components**.

```bash
cd examples/web-showcase
wasm-pack build --target web
# Serve the generated files with any static server
```

**Headless Showcase** - Pure logic without rendering
```bash
cargo run --bin headless-showcase
```

### C/C++ Examples

**C Example** - Manual memory management
```bash
cd examples/c-example
make run
```

**C++ Example** - Modern RAII with exceptions
```bash
cd examples/cpp-example  
make run
```

### Native Window Example

**Native Window** — minimal `mikui-graphics` smoke: opens a `winit` window via the
`ApplicationHandler` shell and paints a clear color + a single quad through
the HUD `Scene` API. Any visual regression in the HUD pipeline shows up here.

```bash
cargo run -p native-window --release
```

On macOS, `MIKUI_APPKIT=1 cargo run --locked -p native-window --release`
opens a [retained text form in an AppKit-owned window](/examples/native-window/README.md).
The default remains the winit quad.

An isolated owned-app font preference demo uses existing registered SFNT faces,
with visible **Use plain font** and **Restore authored font** actions:

```bash
cargo run -p mikui-graphics --example plain_font --locked
cargo run -p mikui-graphics --example plain_font --locked -- --scale=2
```

This opt-in recipe preserves native/HUD defaults. See the
[native plain-font evidence and API recipe](/docs/reports/native-plain-font-204/README.md).

### Native Menu & Tray Example

**Native Menu & Tray** — `mikui-native` (#555) end to end: a real macOS
menu bar (an app menu, a "View > Appearance" submenu, and a "Window" menu
macOS auto-populates) plus a tray/status item, wired to a plain `winit`
window. Built directly on `winit`, not `mikui-graphics` — a menu bar and a
tray icon are an `NSApplication`-level concern, not a rendering one.
Off macOS, `mikui-native`'s menu/tray calls are documented no-ops, so this
still opens a plain window there with nothing else to see.

```bash
cargo run -p native-menu-tray
```

### Python Example

> ℹ **`mikui-py` builds on Python 3.9–3.14.** The PyO3 0.29.0 bump
> ([#5](https://github.com/mikbry/ui/issues/5)) cleared the old Python
> 3.13 ceiling, so the full workspace — including `mikui-py` — tests on a
> current interpreter.

**Python Example** - PyO3 bindings with exception handling
```bash
cd examples/python-example

# Build the Python bindings first
cd ../../crates/py
uv venv && source .venv/bin/activate    # any Python 3.9–3.14
maturin develop --release

# Run the Python example
cd ../../examples/python-example
python main.py
```

### Key Features Demonstrated

- ✅ **Unified API**: Same UI code works across console, web, and native
- ✅ **Error Handling**: Proper error propagation with platform-specific types
- ✅ **Memory Safety**: Automatic cleanup in Rust/C++, manual in C
- ✅ **Styling**: Tailwind-like utility classes work everywhere
- ✅ **Components**: Views, Text, Buttons with multiple variants

---

## 🧪 Local Verification

Before opening a PR, run the workspace checks. The default `mikui-py` test
path does **not** link `libpython` (PyO3's `extension-module` feature
provides the symbols at load time), so the everyday loop runs the full
workspace — `mikui-py` included — with no Python toolchain required.
`mikui-c` is likewise in-matrix: the Sprint 4 handle-based rewrite added
`// SAFETY:` annotations on every `unsafe` block and `mikui-c` re-entered
the CI matrix (build + clippy + test) as of v0.5.0.

```bash
# Everyday loop — full workspace, no Python toolchain required
cargo build   --workspace
cargo test    --workspace
cargo clippy  --workspace --all-targets -- -D warnings
cargo fmt     --all -- --check
```

The Python bindings additionally carry two interpreter-linked tests
(byte-identical snapshot parity + a live `import mikui` smoke). They are
feature-gated behind `parity-test` (which enables `pyo3/auto-initialize`
and links a real `libpython`), so they stay out of the default path. Run
them against any Python 3.9–3.14 interpreter with:

```bash
# Python binding verification (links libpython via PYO3_PYTHON)
PYO3_PYTHON=$(which python3) cargo test -p mikui-py \
  --no-default-features --features "parity-test,console" --locked
```

Backend-specific feature checks for the bridge crate:

```bash
cargo test -p mikui                                              # default: the window renderer
cargo test -p mikui --no-default-features --features console     # console backend smoke
cargo test -p mikui --no-default-features                        # no renderer: the init-error path
```

Native WGPU smoke (opens a winit window, paints a single quad via the HUD
`Scene` API):

```bash
cargo run -p native-window --release
```

The web backend is exercised by `examples/web-showcase` via `wasm-pack`.
For application-owned themes, see the opt-in [public Card, Image, and
disabled Button CSS recipe](/crates/web/README.md). The standalone
[browser recipe smoke](/examples/web-recipe-smoke/README.md) checks computed
styling and overlapping disabled controls without showcase assets. The
[shadcn/ui parity fixture](/examples/shadcn-parity/README.md) renders Card
and Button side by side against a pinned shadcn/ui reference, with a
reproducible screenshot workflow and a behavior/accessibility comparison.
The bridge-crate `cargo test` runs cover the contract + dispatch surface only.

---

## 🔮 Current Capabilities & Direction

### ✅ Current capabilities (v0.8.0)

- **Shared contract** — `mikui-core` component model (`View` / `Text` /
  `Button`), headless state/variant logic, theme / layout / input contracts.
- **Console backend** — `mikui-console`, crossterm-driven terminal UI.
- **Web backend** — `mikui-web`, DOM construction via `web-sys` / WebAssembly.
- **Native WGPU pipeline** — `mikui-graphics` ships a HUD-style 2D scene API
  (quads, panels, hit regions, theme-aware variant resolvers) plus a
  `winit` `ApplicationHandler` shell so a native window is one call away.
- **Text system** — `mikui-text` defines a `TextSystem` trait with a
  from-scratch bitmap implementation (`BitmapTextSystem`). No external
  text-stack dependencies. The bitmap path is the current default and
  stays as the permanent debug-fallback / visual-regression oracle.
- **First shadcn-aligned atoms** — `Badge` (6 variants, plus an overlay
  mode that doesn't disturb layout), `Dot` (status variants + halo +
  animation modifiers), and `Tooltip` (hover- or focus-triggered, with
  viewport-aware placement) in `mikui-graphics`.
- **CI** — `fmt`, `clippy -D warnings`, `test`, and release build fully
  gated.

### 🚧 Active direction

- **Component surface** — expand the shadcn-aligned atom set on top of
  `mikui-graphics`.
- **Layout engine** — flexbox-style layout integration for the shared
  contract.
- **RSX macro** — JSX-like authoring is a target ([#76](https://github.com/mikbry/ui/issues/76)).
  The previous `mikui-rsx` placeholder crate was deleted in Sprint 6 (#74); a
  future implementation would land as a new crate when the design is scoped.
- **Native text rendering** — extending `mikui-text` beyond the bitmap
  prototype is on the roadmap. The specific approach is internal; the
  trait surface is the public contract.
- **FFI hardening** — `mikui-c` is gated in CI (build + clippy + test) with
  `// SAFETY:` annotations on every `unsafe` block since the Sprint 4
  handle-based rewrite; `mikui-py` builds + tests on Python 3.9–3.14 since
  the PyO3 0.29.0 bump ([#5](https://github.com/mikbry/ui/issues/5)).

### 🔮 Longer-horizon

- Mobile (iOS / Android) backends.
- JavaScript / TypeScript bindings.
- Accessibility, theming polish, hot reload.

mikui is an open UI framework that drives its own internal work first;
public roadmap detail tracks shipped capabilities rather than aspirational
plans. Sprint-by-sprint direction beyond what's in this list lives in
project issues, not the README.

---

## 📜 Releases

See [CHANGELOG.md](/CHANGELOG.md) for release notes.

---

## 💬 Community

* Website: [miklabs.com/ui](https://miklabs.com/ui) (coming soon)
* GitHub Discussions: [github.com/mikbry/ui/discussions](https://github.com/mikbry/ui/discussions)
* Discord: *coming soon*

---

## ⚖️ License

MIT or Apache 2.0 (permissive, no GPL headaches).
