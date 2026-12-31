# mikui C/C++ Bindings

This directory contains C and C++ bindings for the mikui UI library, enabling developers to create cross-platform applications using C or C++.

## Structure

```
bindings/
├── cpp/
│   └── mikui.hpp          # Modern C++ wrapper (C++17)
└── README.md             # This file
```

## Features

- **Cross-platform**: Works on Linux, macOS, and Windows
- **Memory safe**: RAII in C++, proper cleanup functions in C
- **Modern C++**: C++17 features like smart pointers and method chaining
- **Exception safety**: C++ wrapper converts errors to exceptions
- **Zero-cost abstractions**: C++ wrapper is header-only with minimal overhead

## Quick Start

### C++ (Recommended)

```cpp
#include "mikui.hpp"

int main() {
    try {
        auto app = mikui::createApp();
        auto root = app->root();
        auto container = app->viewChild(root, "container");
        app->textChild(container, "Hello, World!",
                       mikui::TextVariant::Heading1, "text-xl font-bold");
        app->buttonChild(container, "Click me!", mikui::ButtonVariant::Primary);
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
    MikuiNodeId container = mikui_app_view_child(app, root, "container");
    mikui_app_text_child(app, container, "Hello, World!",
                        MIKUI_TEXT_HEADING_1, "text-xl font-bold");
    mikui_app_button_child(app, container, "Click me!", MIKUI_BUTTON_PRIMARY, "",
                          (MikuiActionId){UINT32_MAX, UINT32_MAX});

    MikuiResult result = mikui_app_run_console(app);
    mikui_app_free(app);
    return result.code == MIKUI_SUCCESS ? 0 : 1;
}
```

## Building

### Prerequisites

- Rust toolchain (for building the mikui library)
- C/C++ compiler (gcc, clang, or MSVC)
- Make (optional, for using provided Makefiles)

### Steps

1. **Build the Rust library**:
   ```bash
   cd /path/to/mikui
   cargo build --release -p mikui-c
   ```

2. **Build C example**:
   ```bash
   cd examples/c-example
   make
   ```

3. **Build C++ example**:
   ```bash
   cd examples/cpp-example
   make
   ```

## API Reference

### C++ API (mikui.hpp)

#### Classes

- **`mikui::App`**: Main application class with RAII semantics
- **`mikui::MikuiException`**: Exception class for error handling

#### Methods

- **`App::root()`**: Return the runtime tree's root `NodeId`.
- **`App::viewChild(parent, className)`**: Append a view under `parent`.
- **`App::scrollAreaChild(parent, className)`**: Append a viewport-clipping scroll area under `parent` (#339). Mirrors `viewChild` exactly; only the `NodeKind` tag differs (#562).
- **`App::textChild(parent, content, variant, className)`**: Append text.
- **`App::buttonChild(parent, label, variant, className, onPress)`**: Append an enabled button (original six-argument C ABI). Pass `mikui::kNoAction` for no callback.
- **`App::textFieldChild(parent, value, placeholder, className, disabled, invalid, id)`**: Append a text field under `parent` (#592).
- **`App::imageChildFromBytes(parent, bytes, fit, className)`**: Append an image under `parent`, sourced from already-encoded PNG or WebP `bytes` (#320). Sniffs the format and decodes once to recover width/height; returns an invalid `NodeId` if `bytes` does not decode as a recognized format.
- **`App::imageChildFromTexture(parent, textureHandle, width, height, fit, className)`**: Append an image under `parent`, sourced from a GPU texture the host already registered with its own renderer (#320). `width`/`height` are the host's own.
- **`App::removeNode(node)`**: Remove `node` and every descendant, unregistering any action a removed button held (#83). Throws `MikuiException` if `node` is stale/missing or names the root (#562).
- **`App::registerCallback(callable)`**: Register a `std::function<void()>` and get an `MikuiActionId`. `App` owns the callable for its own lifetime. The callback fires both through `App::fireAction` and through real console-driven activation (Enter/Space on the button it's attached to) — the latter previously never reached a C++-registered callback at all (#562).
- **`App::fireAction(id)`**: Fire a registered callback directly, without driving the console — for tests/harnesses (mirrors `mikui_app_fire_action`).
- **`App::resolve(selector)`**: Resolve a `Selector` to exactly one live node (#592, FFI exposure of #577). Returns an invalid `NodeId` (see `NodeId::valid()`) if it matched zero or more than one.
- **`App::press(selector)`**: Resolve `selector` to an enabled `Button` with a registered `onPress` and fire it — the selector-driven equivalent of `fireAction`.
- **`App::setValue(selector, value)`**: Resolve `selector` to an enabled `TextField` and replace its value.
- **`App::setFocus(selector)`**: Resolve `selector` to an enabled `TextField` and focus it.
- **`App::runConsole()`**: Start the real interactive console backend (Sprint 4 restored — pre-Sprint-4 round-7 shipped a stub).
- **`App::snapshotJson()`**: Canonical JSON snapshot of the tree (parity test fixture).

`App::press`/`setValue`/`setFocus` throw `MikuiException` on failure; `e.code()` names the specific reason (`MIKUI_SELECTOR_NOT_FOUND`/`MIKUI_SELECTOR_AMBIGUOUS`/`MIKUI_WRONG_NODE_KIND`/`MIKUI_NODE_DISABLED`/`MIKUI_NO_ACTION`), not just `e.what()`'s message text (#592).

- **`mikui::Selector`**: Strongly-typed selector, built through one of four static factories — `Selector::label(text)`, `Selector::placeholder(text)`, `Selector::byClass(token)` (named `byClass`, not `class`, a C++ keyword), `Selector::id(node)` — mirroring `mikui_runtime::interact::Selector`'s own four variants (#592).

A callback that throws is caught at the FFI boundary (a C++ exception can
never safely cross into Rust) and rethrown by whichever of
`App::fireAction`/`App::runConsole` invoked it, once that call returns —
wrap the call site in a normal `try`/`catch` (#562).

A callback fired during a real `App::runConsole` session can safely
re-enter `App`/the C ABI on the same `app` handle — e.g. removing its own
button — and will see and mutate the tree actually on screen, not a
disconnected empty copy (#562 follow-up).

`App` is the move-only RAII type — its constructor/destructor manage the
underlying `MikuiApp*` whether an instance lives on the stack or behind a
`unique_ptr`. `mikui::createApp()` (used by every example above) is a
convenience factory equivalent to `std::make_unique<App>()`; it does not
compete with `App` being RAII (#562).

#### Enums

- **`mikui::ButtonVariant`**: Primary, Secondary, Destructive, Outline, Ghost, Link.
- **`mikui::TextVariant`**: Body, Heading1, Heading2, Heading3, Caption, Label, Code.
- **`mikui::ImageFit`**: Contain, Cover (#320).

### C API (mikui.h)

#### Types

- **`MikuiApp*`**: Opaque application handle.
- **`MikuiNodeId`**: `(index, generation)` pair identifying a node — generation guards against use-after-free.
- **`MikuiActionId`**: Same shape, separate arena, identifies an action callback.
- **`MikuiResult`**: Operation result with `MikuiErrorCode` + message string.
- **`MikuiSelector`**: `{ kind, text, id }` — `repr(C)` mirror of `mikui_runtime::interact::Selector` (#592). `kind` is one of the `MIKUI_SELECTOR_LABEL`/`_PLACEHOLDER`/`_CLASS`/`_ID` constants (plain `int`, not a native enum — see `MikuiSelector`'s own doc in `mikui.h` for why); `text` is read for the first three, `id` for `_ID`.

#### Functions

- **`mikui_app_new()`** / **`mikui_app_free(app)`**: Lifecycle.
- **`mikui_app_root(app)`**: Return root `NodeId`.
- **`mikui_app_view_child(app, parent, class_name)`**: Append view under `parent`.
- **`mikui_app_text_child(app, parent, content, variant, class_name)`**: Append text.
- **`mikui_app_button_child(app, parent, label, variant, class_name, on_press)`**: Append an enabled button (original six-argument C ABI).
- **`mikui_app_button_child_with_disabled(app, parent, label, variant, class_name, on_press, disabled)`**: Append a button with explicit state (`0` enabled, any nonzero value disabled).
- **`mikui_app_text_field_child(app, parent, value, placeholder, class_name, disabled, invalid, id)`**: Append a text field under `parent` (#592); `id` may be NULL.
- **`mikui_app_image_child_from_bytes(app, parent, bytes, bytes_len, fit, class_name)`**: Append an image under `parent`, sourced from already-encoded PNG or WebP `bytes` (#320). Sniffs the format and decodes once to recover width/height; returns `MikuiNodeId{UINT_MAX, UINT_MAX}` if `bytes` does not decode as a recognized format or `fit` is not a `MIKUI_IMAGE_FIT_*` constant.
- **`mikui_app_image_child_from_texture(app, parent, texture_handle, width, height, fit, class_name)`**: Append an image under `parent`, sourced from a GPU texture the host already registered with its own renderer (#320). `width`/`height` are the host's own.
- **`mikui_app_register_callback(app, fn, user_data)`**: Register C callback, returns `MikuiActionId`.
- **`mikui_app_resolve(app, selector)`**: Resolve a `MikuiSelector` to exactly one live node (#592, FFI exposure of #577). Returns `MikuiNodeId{UINT_MAX, UINT_MAX}` if it matched zero or more than one, with no way to tell which apart from the return value alone.
- **`mikui_app_resolve_checked(app, selector, MikuiNodeId* out_node)`**: Same resolution as `mikui_app_resolve`, but side-effect-free *and* reports the specific reason (`MIKUI_SELECTOR_NOT_FOUND` vs `MIKUI_SELECTOR_AMBIGUOUS`) through the returned `MikuiResult` rather than only a bare sentinel.
- **`mikui_app_press(app, selector)`**: Resolve `selector` to an enabled `Button` with a registered `on_press` and fire it — the selector-driven equivalent of `mikui_app_fire_action`.
- **`mikui_app_set_value(app, selector, value)`**: Resolve `selector` to an enabled `TextField` and replace its value.
- **`mikui_app_set_focus(app, selector)`**: Resolve `selector` to an enabled `TextField` and focus it.
- **`mikui_app_run_console(app)`**: Run the real interactive console backend.
- **`mikui_app_snapshot_json(app)`**: Allocates a JSON snapshot string (host frees with `mikui_free_error_message`).

`mikui_app_press`/`_set_value`/`_set_focus`/`_resolve_checked` report *why* through the returned `MikuiResult.code` — in addition to the five original `MikuiErrorCode` values (0–4), five additive ones (5–9, #592) mirror `mikui_runtime::interact`'s `ResolveError`/`InteractError` one-to-one: `MIKUI_SELECTOR_NOT_FOUND`, `MIKUI_SELECTOR_AMBIGUOUS`, `MIKUI_WRONG_NODE_KIND`, `MIKUI_NODE_DISABLED`, `MIKUI_NO_ACTION`.

The C++ `App::buttonChild` wrapper uses the disabled-aware entry point with a
trailing `bool disabled = false`; Python `App.button_child` likewise defaults
`disabled=False`. Disabled buttons dim and suppress UI activation. Explicit
`fire_action` calls still invoke registered callbacks. The Rust runtime keeps
`push_button`/`push_button_unchecked` as enabled-only constructors and adds
`push_button_with_disabled`/`push_button_with_disabled_unchecked`.

C++ migration: ordinary calls keep working through the default argument, but
`App::buttonChild` now has six parameters rather than five. Code storing its
exact member-function-pointer type must append `bool`; default arguments do
not apply when calling through the pointer:

```cpp
using ButtonChild = mikui::NodeId (mikui::App::*)(
    mikui::NodeId, const std::string&, mikui::ButtonVariant,
    const std::string&, MikuiActionId, bool);
ButtonChild addButton = &mikui::App::buttonChild;
// Given a mikui::App object named app:
// (app.*addButton)(app.root(), "Enabled", mikui::ButtonVariant::Primary,
//                  "", mikui::kNoAction, false);
```

The generated C header and both exported entry points can be exercised on macOS:

```sh
cargo build -p mikui-c --locked
cc -std=c11 -Wall -Wextra -Werror -I crates/c/include \
  crates/c/tests/button_abi.c -L target/debug -lmikui_c \
  -Wl,-rpath,"$PWD/target/debug" -o /tmp/mikui-button-abi
/tmp/mikui-button-abi
```

The C++ wrapper (`bindings/cpp/mikui.hpp`) has its own smoke test exercising
`App` end to end, including a `registerCallback`/`fireAction` round trip:

```sh
cargo build -p mikui-c --locked
c++ -std=c++17 -Wall -Wextra -Werror -I crates/c/include -I bindings/cpp \
  crates/c/tests/cpp_wrapper.cpp -L target/debug -lmikui_c \
  -Wl,-rpath,"$PWD/target/debug" -o /tmp/mikui-cpp-wrapper
/tmp/mikui-cpp-wrapper
```

## Styling

Both C and C++ APIs support CSS-like class names for styling:

```cpp
auto root = app->root();
auto row = app->viewChild(root, "flex items-center justify-between");
app->textChild(row, "Title", mikui::TextVariant::Heading1,
               "text-4xl font-bold text-center");
app->buttonChild(row, "Submit", mikui::ButtonVariant::Primary, "px-4 py-2");
```

Common classes:
- **Layout**: `flex`, `grid`, `container`, `mx-auto`
- **Spacing**: `p-4`, `px-2`, `py-1`, `m-4`, `gap-2`
- **Typography**: `text-xl`, `font-bold`, `text-center`
- **Colors**: `text-primary`, `bg-secondary`, `border-gray`

## Error Handling

### C++
```cpp
try {
    app->runConsole();
} catch (const mikui::MikuiException& e) {
    std::cout << "Error: " << e.what() << " (code: " << e.code() << ")" << std::endl;
}
```

### C
```c
MikuiResult result = mikui_app_run_console(app);
if (result.code != MIKUI_SUCCESS) {
    printf("Error: %s\n", result.message);
    mikui_free_error_message((char*)result.message);
}
```

## Platform Support

| Platform | Status | Notes |
|----------|---------|-------|
| Linux    | ✅ Supported | Tested on Ubuntu, Debian, Fedora |
| macOS    | ✅ Supported | Requires Xcode command line tools |
| Windows  | 🚧 Planned | MSVC and MinGW support coming soon |

## Examples

See the `examples/` directory for complete working examples:
- [`c-example/`](../examples/c-example/): Simple C application
- [`cpp-example/`](../examples/cpp-example/): Modern C++ application

## Contributing

Contributions are welcome! Please see the main project [CONTRIBUTING.md](../CONTRIBUTING.md) for guidelines.

## License

This project is licensed under MIT OR Apache-2.0. See [LICENSE-MIT](../LICENSE-MIT) and [LICENSE-APACHE](../LICENSE-APACHE).