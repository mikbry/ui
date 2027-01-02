# ADR 0022 — Application core: application, window, platform

## Status

Accepted, 2026-12-19, by the maintainer. Proposed 2026-12-18; revised
2026-12-19 after the maintainer's review ([issue
#1218](https://github.com/mikbry/ui/issues/1218)). Records the application core
decided on 2026-12-17. Amended 2026-12-22 for design systems, adapters and
platform capabilities: see the [amendment](#amendment-of-2026-12-22) at the
end, which is proposed and awaits the maintainer's confirmation. The text
before it is unchanged.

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
  before the maintainer confirms this ADR. Status on 31 December 2026:
  `Application` runs on the trait in the winit window and in the AppKit window;
  the deprecated `Mikui` keeps its own loops.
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

## Amendment of 2026-12-22

Proposed ([issue #1284](https://github.com/mikbry/ui/issues/1284)); awaiting
the maintainer's confirmation. [ADR 0023](0023-component-ownership.md) makes
the design system a selection and [ADR 0024](0024-design-adapters.md) adds
design adapters and system requests. This amendment says what the application,
the window and the platform trait hold for them. What an adapter may do, how
conflicts end and how a request is reported stay in ADR 0024. All spellings are
proposals.

### Selecting a design system and installing adapters

The application holds the default design system and an ordered list of
adapters. Without any call, the design system is Kit when the build contains
it, else Basic, and the list is empty. The three programs differ by one line:

```rust
// Target API, not compiled. `settings` builds the window's view.
use mikui::prelude::*;

// Kit, the default.
fn kit() -> Result<(), MikuiError> {
    Application::new()?
        .window(Window::new().title("Settings").child(settings()))
        .run()
}

// Basic, unstyled.
fn basic() -> Result<(), MikuiError> {
    Application::new()?
        .design_system(Basic)
        .window(Window::new().title("Settings").child(settings()))
        .run()
}

// Kit with Apple's rules; needs the `apple` feature.
fn apple() -> Result<(), MikuiError> {
    Application::new()?
        .adapter(Apple::system())
        .window(Window::new().title("Settings").child(settings()))
        .run()
}
```

With the other import the names are the same:

```rust
// Target API, not compiled.
use mikui::*;

fn apple() -> Result<(), MikuiError> {
    mikui::Application::new()?
        .adapter(Apple::system())
        .window(Window::new().title("Settings").child(settings()))
        .run()
}
```

### What a window inherits

| Setting | A window without its own | A window with its own |
|---|---|---|
| design system | the application's | replaces the application's |
| adapters | the application's | adds to the application's, or removes or replaces an inherited one |
| appearance (light or dark, accent) | the application's | replaces the application's |
| choices the user made in the application (contrast, reduced motion, target size and so on) | the application's | adds to the application's, and cannot cancel an accessibility need stated there |

A window inherits by reference, not by copy: a later change on the application
reaches every open window that has not replaced the setting, including one that
only added to it. "Appearance" in the application's list above is therefore the
application's default. Locale and text direction stay as that section says.

On a browser page, each mount is an application with its own window, so its
settings are its own. Preferences that the page shares, such as contrast, reach
every mount through the platform, so each window's snapshot starts from the
same page values.

### Registration belongs to the application

The lowering registry (`LoweringRegistry`, today one per `Mikui`, filled with a
fixed list in `mikui-core`) belongs to the application, neither to a window nor
to the process. The facade fills it with the layers compiled in, and the
application may register its own components on it. All windows of the
application use it; two applications in one process do not share it.
Registering a component or compiling an adapter selects nothing: selection is
the previous section.

### Invalidation per window

- The application does not resolve styles. Each window resolves its own tree,
  from the inherited settings and its own snapshot of capabilities and
  preferences.
- When one of those inputs changes, only the windows that use the changed value
  are resolved again. A window that has replaced a setting does not follow
  changes to it.
- Resolving again keeps logical identity, focus, selection and text being
  edited, and does not rebuild the caches shared by the application. When it
  chooses another composition, nodes may be replaced: their ids are retired and
  focus is mapped as ADR 0024 says under "Identity".
- When a new adapter list set on the application is invalid for one of the
  windows that inherit it, it is refused for all of them, and each keeps its
  previous list. Otherwise windows with the same settings would differ
  silently. `set_effects` protects one window only, so when it fails for one of
  them, the application restores the previous effects of the windows it had
  already changed before it returns the error.
- Opening a window follows ADR 0024's start-up rules: when the list it would
  inherit is invalid for it, the window is not opened and the error is
  returned.

### Additions to the platform trait

```rust
// Sketch, not compiled. Added to `Platform`; the types are neutral and live in
// `mikui-core`.

/// What this window can do now: materials, menus and other services, system
/// metrics, and whether the application may change the window.
fn capabilities(&self, id: WindowId) -> Capabilities;
/// The system's settings for this window: reduced transparency, contrast,
/// reduced motion, appearance and so on.
fn system_preferences(&self, id: WindowId) -> Preferences;
/// Replace the window's system effects (materials) as a whole, and answer for
/// each what was applied. When an effect marked required cannot be applied, it
/// is an error and the previous effects stay.
fn set_effects(&mut self, id: WindowId, effects: &[EffectRequest]) -> Result<Vec<EffectOutcome>, PlatformError>;
```

- **Changes are events.** The platform reports a change of capabilities or
  preferences, or an effect that failed after it was applied, as an event of
  the window, which then takes a new snapshot.
- **The platform checks ownership itself.** An embedded or borrowed window has
  to allow a change of its material or chrome. `capabilities` says whether it
  does, and `set_effects` checks again, because the answer may have changed.
- **What cannot be offered is said.** A terminal, a browser page, an embedding
  that grants nothing and the test platform report an effect as unavailable, as
  other services report "not supported". The test platform also lets a test set
  the capabilities, the preferences and the outcomes.
- **Native objects stay behind the trait.** No view, material object or handle
  crosses it. On macOS their lifetimes follow [ADR
  0017](0017-macos-native-windowing-and-input.md).

### Consequences of the amendment

- `Application`, `Window` and the one-line `mikui::run` stay the only public
  entry points; design systems and adapters are settings on the first two, not
  a second application API. They come after the entry points themselves
  ([#1238](https://github.com/mikbry/ui/issues/1238)).
- Costs: three more methods for each platform implementation, and settings that
  each window has to track.
- Alternative rejected: one design system and adapter list for the whole
  process. Two mounts on one page, or an inspector window with its own look,
  could not differ.

## Amendment of 2027-01-02

### What a window system reported, and the window itself

Three more methods of the platform trait, each with a default that does or
gives nothing, so a platform without a window system does not implement them
([#1166](https://github.com/mikbry/ui/issues/1166)):

```rust
fn take_window_report(&mut self) -> Option<WindowReport> { None }
fn host_window(&self, id: WindowId) -> Option<Rc<dyn HostWindow>> { None }
fn stop(&mut self) {}
```

- `take_window_report` gives what is behind the event that is being delivered:
  a neutral `WindowEvent`, resumed, suspended, or typed text. The event itself
  says less (`Input`, `Redraw`, `Resized`, `Native`), and the order of a turn
  rests on those coarse events. So the report is asked for during the turn and
  is not a further variant of `PlatformEvent`. Taking it takes it away: one
  handler reads it.
- `host_window` gives the window as `HostWindow`, for whoever draws in it. No
  type of a window system crosses the trait; the platform that made the window
  finds its own type again through `HostWindow::as_any`.
- `stop` ends `run` after the event at hand. The handler of an application
  returns nothing, so a host that cannot go on (no window, no renderer) keeps
  its error, asks for the end and returns the error when `run` has ended.
- Cost: a host that wants the full report must ask the platform inside the
  handler of the event, not later.
