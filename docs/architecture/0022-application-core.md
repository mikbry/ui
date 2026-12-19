# ADR 0022 — Application core: application, window, platform

## Status

Accepted, 2026-12-19, by the maintainer. Proposed 2026-12-18; revised
2026-12-19 after the maintainer's review
([issue #1218](https://github.com/mikbry/ui/issues/1218)). Records the
application core decided on 2026-12-17.

## Context

Today there is no shared application object. Each renderer has its own
application type with its own state: `WgpuApp`
(`crates/graphics/src/app.rs:236`, in a file of about 20,000 lines), the Web
renderer's `Mikui` (`crates/web/src/high_level.rs:36`), `ConsoleApp`
(`crates/console/src/app.rs:28`) and `MikuiApp` in the C bindings
(`crates/c/src/lib.rs:45`). The `Mikui` of `mikui-core`
(`crates/core/src/components/mod.rs:439`) holds only the tree. The public
`Mikui` (`crates/mikui/src/lib.rs:115-145`) wraps exactly one of the renderer
types, chosen at compile time by a Cargo feature, which is why the renderer
features exclude each other. `PlatformHost` (`crates/core/src/platform.rs:78`)
covers clipboard and share only. Focus state lives in several places.

As a result most examples build their own event loop, state and font loading
instead of using the public API: of the 57 examples counted on 2026-12-17, 13 implement the windowing
event handler themselves, the six `*-dom` examples are functions exported to
JavaScript, and 12 load their own font. The README's program is not compiled
anywhere.

## Decision

Introduce one application core shared by the three renderers. Terms are those
of [ADR 0018](0018-vocabulary-and-layers.md).

### Three registers

An application deals with three things, and each has its own contract.

- **Views** are immediate-mode authoring over the retained tree: a function
  from state to a tree, re-run and reconciled.
- **The retained tree** is the contract every renderer implements.
- **The scene** is immediate painting, in the Graphics renderer only, with no
  layout, focus or accessibility.

Views produce the retained tree. The Graphics renderer turns the tree into a
scene. Application code may also paint a scene directly on Graphics, and then
takes on what the tree would have given it: layout, focus and accessibility.

### Application

One per process, with one exception: on a browser page, each independent
mount is its own application (see "Applications with one window" below). It
owns the shared state; commands and the keymap; tasks and
wake (a handle another thread uses to wake the event loop); locale, text
direction and appearance (light or dark, accent); fonts; the event loop; the
renderer state shared by all windows; and the list of windows.

### Window

Zero or more per application. A window owns its tree, its focus, hover, scroll
and text-editing state, its overlay stack, its per-window renderer state (for
Graphics, its scene) and its surface. A dialog or a menu may be its own window.
The window also owns the instance of its accessibility tree (see
"Accessibility" below).

### Platform trait

One implementation per environment: winit, AppKit, Windows, a browser page, a
terminal, and embedding in another engine (the embedder supplies the surface
and the events). `PlatformHost` grows into this trait and stays in
`mikui-core`. A test platform implements it without a window system.
Each implementation also owns the operating-system accessibility bridge for
its environment (see "Accessibility" below).

```rust
// Sketch, not compiled.
pub trait Platform {
    /// Create a window and its surface.
    fn create_window(&mut self, options: &WindowOptions) -> Result<WindowId, PlatformError>;
    /// Close a window and release its surface.
    fn close_window(&mut self, id: WindowId);
    /// Run the event loop until the application exits. On a browser page
    /// it registers callbacks that own the application state and returns
    /// at once; the browser's own loop then drives them.
    fn run(&mut self, app: ApplicationState) -> Result<(), PlatformError>;
    /// Wake the event loop from any thread. This method is the cross-thread
    /// wake helper; there is no other.
    fn wake_handle(&self) -> WakeHandle;
    /// Read the clipboard; `done` runs once with the result, because a
    /// browser page cannot answer synchronously.
    fn clipboard_read(&mut self, done: Box<dyn FnOnce(Result<String, PlatformError>)>);
    /// Write the clipboard; `done` runs once with the result, because a
    /// browser page can deny the write after this call returns. Cut
    /// deletes the selection only when `done` reports success, as
    /// `PlatformHost::copy_to_clipboard_then` does today.
    fn clipboard_write(&mut self, text: &str, done: Box<dyn FnOnce(Result<(), PlatformError>)>);
    /// Tell the input method (IME) where the caret is and what is composed.
    fn set_ime_area(&mut self, id: WindowId, caret: Rect, enabled: bool);
    /// Set the pointer cursor shape.
    fn set_cursor(&mut self, id: WindowId, cursor: CursorKind);
    /// Ask for a timer event after a delay.
    fn set_timer(&mut self, delay: Duration, token: TimerToken);
    /// Install the application menu or a window's menu.
    fn set_menu(&mut self, id: Option<WindowId>, menu: &Menu);
    /// Open the native share sheet; an error when the platform cannot
    /// start the request, so the caller can offer a fallback.
    fn share(&mut self, request: &ShareRequest) -> Result<(), PlatformError>;
    /// To come. Show, update or remove the system tray icon and its menu.
    fn set_tray(&mut self, tray: Option<&Tray>) -> Result<(), PlatformError>;
    /// To come. Open the system file dialog; `done` runs once with the chosen paths.
    fn file_dialog(&mut self, request: &FileDialogRequest, done: Box<dyn FnOnce(Result<Vec<PathBuf>, PlatformError>)>);
    /// To come. Show a system alert; `done` runs once with the chosen button.
    fn alert(&mut self, request: &AlertRequest, done: Box<dyn FnOnce(Result<AlertButton, PlatformError>)>);
    /// To come. Post a system notification.
    fn notify(&mut self, notification: &Notification) -> Result<(), PlatformError>;
}
```

### Accessibility

Accessibility belongs to the platform, not to a renderer.

| Part | Lives in | Today |
|---|---|---|
| Semantics (role, name, actions) on nodes | `mikui-runtime` (`crates/runtime/src/semantics.rs`) | already there |
| The neutral accessibility tree | `mikui-a11y` (`crates/a11y`) | already there |
| Bridges to the operating system: AppKit, UI Automation, AT-SPI | each implementation of the platform trait | inside the Graphics renderer's application shell (`crates/graphics/src/app/appkit_accessibility.rs`, `windows_accessibility/`, `linux_accessibility/`); they move out with the platform port |
| ARIA in the DOM | the Web renderer, as `mikui-a11y` attributes on the elements it emits | already there |

A renderer takes no part in accessibility, except Web, whose DOM carries ARIA.
The Platform implementation for an environment builds its bridge from the
window's neutral tree.

### Renderer split

Caches are owned by the application, never by a window, so a second window
reuses them. A window whose surface format is new (for example a transparent
dialog) adds its own pipeline variant to the shared cache; nothing already
cached is rebuilt.

Embedding is the exception to window ownership: the engine lends its device,
queue, encoder and frame target for each frame
([ADR 0012](0012-host-owned-gpu-embedding.md)), so the embedded application
owns no surface, does not present, and records into the engine's single
submission.

The HUD is the application built this way: one window and no platform window
of its own, embedded in an engine through that path. Helpers specific to a HUD
live in `mikui-hud` ([ADR 0013](0013-mkui-goal-and-three-backend-bar.md)),
which no renderer and not `mikui-core` depends on.

| Renderer | Shared by the application | Per window |
|---|---|---|
| Graphics | device, queue, pipelines, glyph atlas and path caches | surface, per-frame buffers, scene |
| Web | style sheet and class registry | the DOM root |
| Console | terminal capabilities and colour mode | the cell buffer |

### Applications with one window: terminal and browser page

A terminal is an application whose platform supports exactly one window, the
terminal itself; overlays stay in the tree. A browser page is an application
with one window, the element it mounts into. Several independent mounts on one
page (today `Mikui::new_in(root_id)` in `crates/web/src/high_level.rs:49`) are
several applications, each with one window. They share no tree, focus or
action state, as today; document-wide preferences such as font mode and
contrast stay shared through the page, as today.
Opening a second window on these platforms returns an error.

### Public API

The type named `Mikui`, `app()` (`crates/mikui/src/lib.rs:466`) and the `run!`
macro (`crates/mikui/src/lib.rs:494`) are replaced by `Application` and
`Window`. The README's step-by-step program (`README.md:35-70`) takes this
shape, with the same names from both spellings and no renderer-specific type in
either. The code below is the target API, not code that compiles today.

```rust
use mikui::*;

fn main() -> Result<(), MikuiError> {
    mikui::Application::new()?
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

```rust
use mikui::prelude::*; // `prelude`: crates/mikui/src/lib.rs:561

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

A single-window program may use the one-line form `mikui::run(view)`.

### One entry point for an application on all three renderers

The application is a library function that builds an `Application`, for example
`pub fn app() -> Result<Application, MikuiError>` in a shared crate; the
planned catalogue application starts this way. Each target has a small
bootstrap that calls it and nothing else.

| Target | Bootstrap allowed |
|---|---|
| Native (Graphics) | `fn main` calls `app()?.run()` |
| Web | the browser start function (`#[wasm_bindgen(start)]`) calls `app()` and `run()`, maps a `MikuiError` to a `JsValue` for its result, and returns once the page is mounted |
| Console | `fn main` calls `app()?.run()`; the Console platform does the terminal set-up (raw mode, alternate screen) and restores the terminal on exit |

Outside that bootstrap, application code imports `mikui` only, never a renderer
crate. Embedding demos are the exception: they own the loop. While the renderer
features still exclude each other, the renderer is chosen by the one enabled
feature of `mikui` in each build: Graphics and Console both build for native
targets, so the target alone does not choose; each build enables exactly one of
`mikui/wgpu`, `mikui/console` or `mikui/web` (for example one small binary
crate per renderer, each with its bootstrap). Choosing the renderer at run
time is later work and needs the features to stop excluding each other.

## Consequences

- Every platform is ported onto the trait: the winit loop in
  `crates/graphics/src/app.rs`, the AppKit platform in
  `crates/graphics/src/appkit_host.rs` and `crates/native` (see
  [ADR 0017](0017-macos-native-windowing-and-input.md)), the Web and Console
  renderers, the embedding path, and the C and Python bindings. None is ported
  before the maintainer confirms this ADR.
- Examples move to the README's shape, and the README's program becomes an
  example compiled in CI for each renderer in both import spellings.
- Focus and input move into the window, so one code path serves all renderers.
- The cross-thread wake helper (the platform trait's `wake_handle`) and the
  keyed-rows helper both land with the application core, not before. The
  keyed-rows helper belongs to the view register: it gives rows the keys that
  reconciliation needs, and builds lists of such rows.
- The legacy immediate-mode scene builder of the Graphics prelude, which
  painted panels straight into a scene, is removed
  ([#1219](https://github.com/mikbry/ui/issues/1219)).
- Costs: a breaking change of the public API (`Mikui`, `app()` and `run!` go);
  a long port of the Graphics renderer's application file; until the port ends,
  two shapes coexist.

## Alternatives considered

**Keep one application type per renderer behind the public `Mikui`.** Rejected:
state, focus and the event loop are written three times, and examples bypass
the public API, as today.

**One window per application, with no application object.** Rejected: a dialog
or a menu as its own window, and shared GPU caches, need an owner above the
window.

**One application with a window per mount on a browser page.** Rejected for
now: it needs state shared across mounts that nothing asks for yet. It can be
revisited when something does.
