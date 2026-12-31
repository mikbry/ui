#![forbid(unsafe_code)]
//! # mikui — bridge crate selecting the right backend at compile time
//!
//! `mikui` is the *bridge crate* of the mikui workspace. End users depend on
//! `mikui` and pick a backend with a Cargo feature; everything else dispatches
//! through the cross-platform component tree from [`mikui_core`].
//!
//! ## Architectural template
//!
//! Every backend in the workspace follows the same three-layer shape:
//!
//! ```text
//!                  +------------------------+
//!                  |          mikui          |  Bridge: picks a backend via
//!                  |  (this crate,           |  features, hands users
//!                  |   Application, Window)  |  `mikui::Application`.
//!                  +-----------+------------+
//!                              |
//!                +-------------+-------------+
//!                |             |             |
//!         +------v-----+ +-----v------+ +----v-------+
//!         |  mikui-web  | |mikui-console| |  mikui-graphics |
//!         |  (DOM)     | | (crossterm)| | (scene)    |
//!         +------+-----+ +-----+------+ +-----+------+
//!                |             |             |
//!                +-------------+-------------+
//!                              |
//!                  +-----------v------------+
//!                  |       mikui-core        |  Contract: components, headless
//!                  |     (shared types)     |  logic, theme, layout, events.
//!                  +------------------------+
//! ```
//!
//! - **Contract crate** ([`mikui_core`]) — defines `View` / `Text` / `Button`,
//!   headless logic, theme primitives, layout, input events. Depends on no
//!   backend.
//! - **Backend crates** (`mikui-web`, `mikui-console`, `mikui-graphics`) — each
//!   exposes the same five-module shape:
//!   `app` (backend state), `renderer` (output surface), `components`
//!   (backend-specific projections of the contract), `high_level` (the
//!   `Mikui` entry point), and `prelude`. Depends on [`mikui_core`] only.
//! - **Bridge crate** (this crate) — picks **exactly one** backend at compile
//!   time via Cargo features (`web`, `console`, or `wgpu`) and exports
//!   `Application` and `Window` plus the shared contract. Enabling more than one primary
//!   backend feature is a hard compile error (see ADR 0006): there is no
//!   silent precedence, so feature unification cannot quietly swap the backend
//!   a consumer intended.
//!
//! Adding a new backend means copying the five-module template, depending on
//! [`mikui_core`], implementing `Mikui::new() / .child(...) / .run()`, and
//! threading a feature into `mikui`'s `Cargo.toml`. No contract changes
//! required.
//!
//! ## Using the bridge
//!
//! An application is an [`Application`] with a [`Window`] (ADR 0022). The same
//! names come from `use mikui::*;` and `use mikui::prelude::*;`:
//!
//! ```no_run
//! use mikui::prelude::*;
//!
//! fn main() -> Result<(), MikuiError> {
//!     Application::new()?
//!         .window(Window::new().title("Hello").child(Text::new("hello")))
//!         .run()
//! }
//! ```
//!
//! [`run()`](fn@crate::run) is the short form for one view.
//!
//! With `--features web` the window is mounted into the DOM, with `--features
//! console` it is drawn in the terminal, and with `--features wgpu` it is a
//! native window. Enabling more than one of these is a compile-time error.
//! Without any, [`Application::new`] returns a [`MikuiError`] that says what
//! to enable. For now an application runs exactly one window.
//!
//! Names that belong to one renderer are in `mikui::graphics` and
//! `mikui::console`, each behind that renderer's feature.
//!
//! `Mikui`, `app()` and `run!` still work and are deprecated.

/// Names that belong to the Graphics renderer.
#[cfg(feature = "wgpu")]
pub mod graphics {
    // #311: `Mikui::with_slug_font`'s parameter types, so a caller needs no
    // direct `mikui-text` dependency.
    #[cfg(feature = "slug")]
    pub use mikui_graphics::{CompositeTextSystem, FontId};

    #[cfg(not(target_arch = "wasm32"))]
    pub use mikui_graphics::sidebar::WgpuSidebar;
}

/// Names that belong to the Console renderer.
#[cfg(feature = "console")]
pub mod console {
    pub use mikui_console::ConsoleResizable;
}

// Mirrors `prelude::*` at the crate root (#565) so `use mikui::*;` and
// `use mikui::prelude::*;` resolve to the same set of names. The explicit
// `Mikui` struct defined below shadows `mikui_core::prelude`'s own `Mikui`
// component type, the same way `prelude` below shadows it with its explicit
// `pub use crate::Mikui;`.
pub use mikui_core::prelude::*;
// Application state and async work (ADR 0026), in the root and the prelude.
#[cfg(not(target_arch = "wasm32"))]
pub use mikui_core::state::{spawn_blocking, Blocking, BlockingError, Stop};
pub use mikui_core::state::{
    Panicked, Remote, Resource, ResourceError, Scope, State, StateError, Task, TaskError,
};

// One-primary-backend invariant (see ADR 0006 "Cross-binding identity: one
// primary backend"). The `web`, `console`, and `wgpu` features each select a
// different `Mikui` implementation; enabling more than one is ambiguous, and
// Cargo feature unification across a dependency graph could otherwise pick a
// backend the consumer never intended — silently. Make every conflicting pair
// a hard compile error instead of resolving it by hidden cfg precedence.
//
// Critically, the entire valid implementation below (`struct Mikui`, `impl
// Mikui`, the prelude re-export, and the web error-translation helper) is gated
// on `not(<any conflict>)` so that a conflicting feature set produces *only*
// this `compile_error!` — not a wall of E0124 (duplicate `inner` field) and
// E0308 (mismatched types) noise from two backends' bodies being compiled at
// once. A user who enables `web` + `console` must see one clear message.
#[cfg(any(
    all(feature = "web", feature = "console"),
    all(feature = "web", feature = "wgpu"),
    all(feature = "console", feature = "wgpu"),
))]
compile_error!("mikui: enable exactly one primary backend feature: `web`, `console`, or `wgpu`");

#[cfg(not(any(
    all(feature = "web", feature = "console"),
    all(feature = "web", feature = "wgpu"),
    all(feature = "console", feature = "wgpu"),
)))]
mod application;
// `application::run`, not `crate::run`: that would also name the `run!` macro.
#[cfg(not(any(
    all(feature = "web", feature = "console"),
    all(feature = "web", feature = "wgpu"),
    all(feature = "console", feature = "wgpu"),
)))]
pub use application::{run, Application, Cx, Window};

#[cfg(not(any(feature = "web", feature = "console", feature = "wgpu")))]
const NO_RENDERER: &str = "No mikui backend feature enabled (enable `web`, `console`, or `wgpu`)";

/// Cross-backend `Mikui` app.
///
/// The component tree is built from the shared `mikui-core` model and dispatched
/// to the backend selected by exactly one Cargo feature (`web`, `console`, or
/// `wgpu`). Enabling more than one is a compile-time error; enabling none makes
/// [`Mikui::new`] return an initialization error so library consumers get a clear
/// message instead of a link error.
#[cfg(not(any(
    all(feature = "web", feature = "console"),
    all(feature = "web", feature = "wgpu"),
    all(feature = "console", feature = "wgpu"),
)))]
#[deprecated(
    note = "use `mikui::Application` and `mikui::Window`; the font, platform host, theme toggle and retained-run settings have no replacement yet"
)]
pub struct Mikui {
    #[cfg(feature = "console")]
    inner: mikui_console::prelude::Mikui,
    #[cfg(feature = "web")]
    inner: mikui_web::prelude::Mikui,
    #[cfg(feature = "wgpu")]
    inner: mikui_graphics::prelude::Mikui,
    #[cfg(not(any(feature = "web", feature = "console", feature = "wgpu")))]
    _marker: std::marker::PhantomData<()>,
}

#[cfg(not(any(
    all(feature = "web", feature = "console"),
    all(feature = "web", feature = "wgpu"),
    all(feature = "console", feature = "wgpu"),
)))]
#[allow(deprecated)] // the deprecated type's own methods
impl Mikui {
    /// Create a new [`Mikui`] app for the backend selected by Cargo features.
    ///
    /// Exactly one primary backend feature (`web`, `console`, or `wgpu`) must
    /// be enabled; the selected backend's initialization runs here. With **no**
    /// backend feature enabled this returns an [`MikuiError`]
    /// explaining what to enable, so library consumers get a clear message
    /// instead of an opaque link error.
    ///
    /// The result is a builder: attach a root component tree with
    /// [`child`](Mikui::child), then start the event loop with
    /// [`run`](Mikui::run). Components come from [`mikui_core`] — for example
    /// [`Text`],
    /// [`Button`],
    /// [`View`], and anything implementing
    /// [`Component`].
    ///
    /// # Errors
    ///
    /// Returns an [`MikuiError`] if the backend
    /// fails to initialize, or if no backend feature is enabled.
    ///
    /// # Examples
    ///
    /// With a backend feature enabled, `new` yields an app builder:
    ///
    /// ```no_run
    /// use mikui::prelude::*;
    ///
    /// # fn main() -> Result<(), MikuiError> {
    /// let app = Mikui::new()?.child(Text::new("hello"));
    /// app.run()?;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// With no backend feature enabled, `new` reports the misconfiguration
    /// instead of panicking:
    ///
    /// ```
    /// # #[cfg(not(any(feature = "web", feature = "console", feature = "wgpu")))]
    /// # {
    /// use mikui::prelude::*;
    ///
    /// assert!(Mikui::new().is_err());
    /// # }
    /// ```
    pub fn new() -> Result<Self, MikuiError> {
        #[cfg(feature = "console")]
        {
            let inner = mikui_console::prelude::Mikui::new()?;
            Ok(Self { inner })
        }

        #[cfg(feature = "web")]
        {
            let inner = mikui_web::prelude::Mikui::new().map_err(js_value_to_mikui_error)?;
            Ok(Self { inner })
        }

        #[cfg(feature = "wgpu")]
        {
            let inner = mikui_graphics::prelude::Mikui::new()?;
            Ok(Self { inner })
        }

        #[cfg(not(any(feature = "web", feature = "console", feature = "wgpu")))]
        {
            Err(MikuiError::initialization(NO_RENDERER))
        }
    }

    /// Attach a root component to the app's tree, returning the app for
    /// chaining.
    ///
    /// `child` accepts anything implementing
    /// [`Component`] — the cross-platform
    /// components from [`mikui_core`] such as
    /// [`View`],
    /// [`Text`], and
    /// [`Button`], or your own. Calls chain
    /// builder-style; a typical app nests a
    /// [`View`] container holding
    /// [`Text`] and
    /// [`Button`] leaves.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use mikui::prelude::*;
    ///
    /// # fn main() -> Result<(), MikuiError> {
    /// let app = Mikui::new()?.child(
    ///     View::new()
    ///         .child(Text::new("Counter"))
    ///         .child(Button::new("Increment")),
    /// );
    /// # let _ = app;
    /// # Ok(())
    /// # }
    /// ```
    pub fn child(self, child: impl mikui_core::components::Component + 'static) -> Self {
        #[cfg(any(feature = "web", feature = "console", feature = "wgpu"))]
        {
            Self {
                inner: self.inner.child(child),
            }
        }
        #[cfg(not(any(feature = "web", feature = "console", feature = "wgpu")))]
        {
            let _ = child;
            self
        }
    }

    /// The application's language (BCP 47, such as `"ja"`). It picks the
    /// shapes of Chinese characters in fonts of the system. Only the Graphics
    /// renderer uses it.
    pub fn language(self, language: impl Into<String>) -> Self {
        #[cfg(feature = "wgpu")]
        {
            Self {
                inner: self.inner.language(language),
            }
        }
        #[cfg(not(feature = "wgpu"))]
        {
            let _ = language.into();
            self
        }
    }

    /// Mount responsive navigation and main content in a native WGPU window.
    #[cfg(all(feature = "wgpu", not(target_arch = "wasm32")))]
    pub fn with_sidebar(self, sidebar: graphics::WgpuSidebar) -> Self {
        Self {
            inner: self.inner.with_sidebar(sidebar),
        }
    }

    /// Start the backend's render / event loop for the app.
    ///
    /// The meaning of "returns" depends on the selected backend:
    ///
    /// - **`wgpu`**: blocks on the winit event loop and returns when the
    ///   window is closed.
    /// - **`web`**: mounts the tree into the DOM and returns immediately;
    ///   the browser owns the rendering loop from that point.
    /// - **`console`**: renders and returns immediately for non-interactive
    ///   trees.
    ///
    /// It is the terminal call in the `new` → `child` → `run` builder
    /// flow. Showcase binaries usually go through the [`run!`](macro@crate::run)
    /// macro instead, which wraps this with platform-specific error
    /// conversion.
    ///
    /// # Errors
    ///
    /// Returns an [`MikuiError`] if the backend's
    /// render loop fails, or if no backend feature is enabled.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use mikui::prelude::*;
    ///
    /// # fn main() -> Result<(), MikuiError> {
    /// Mikui::new()?
    ///     .child(Text::new("hello"))
    ///     .run()?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn run(self) -> Result<(), MikuiError> {
        #[cfg(feature = "console")]
        {
            self.inner.run()?;
            Ok(())
        }

        #[cfg(feature = "web")]
        {
            self.inner.run().map_err(js_value_to_mikui_error)
        }

        #[cfg(feature = "wgpu")]
        {
            self.inner.run()
        }

        #[cfg(not(any(feature = "web", feature = "console", feature = "wgpu")))]
        {
            Err(MikuiError::generic("No mikui backend feature enabled"))
        }
    }

    /// Run the console backend with retained rows, preserving selection identity.
    ///
    /// Unchanged frames emit no terminal bytes. Tree updates still rebuild
    /// layout. Callbacks must not write to stdout during this session.
    #[cfg(feature = "console")]
    pub fn run_retained(self) -> Result<(), MikuiError> {
        self.inner.run_retained()?;
        Ok(())
    }

    /// Pair a Slug-registered [`CompositeTextSystem`](graphics::CompositeTextSystem) with the [`FontId`](graphics::FontId)
    /// component text should route through the Slug lane against (#311) —
    /// forwards to the wgpu backend's own `Mikui::with_slug_font`.
    ///
    /// wgpu-only: Slug has no web/console render lane (ADR 0007), and this
    /// crate's own `slug` feature sits behind a *weak* `mikui-graphics?/slug`
    /// dependency edge that is a no-op unless `wgpu` is already enabled —
    /// so this method only exists to call when both features are active
    /// together, matching the shape `slug`'s own forwarding already assumes.
    #[cfg(all(feature = "wgpu", feature = "slug"))]
    pub fn with_slug_font(
        self,
        text_system: graphics::CompositeTextSystem,
        font_id: graphics::FontId,
    ) -> Result<Self, MikuiError> {
        Ok(Self {
            inner: self.inner.with_slug_font(text_system, font_id)?,
        })
    }

    /// Bold/medium-aware sibling of [`Mikui::with_slug_font`] (#434) —
    /// pairs a Slug-registered [`CompositeTextSystem`](graphics::CompositeTextSystem) with up to three
    /// [`FontId`](graphics::FontId)s at once (regular, plus optional bold/medium
    /// counterparts) — forwards to the wgpu backend's own
    /// `Mikui::with_slug_font_weights`.
    ///
    /// wgpu-only, same reasoning as [`Mikui::with_slug_font`].
    #[cfg(all(feature = "wgpu", feature = "slug"))]
    pub fn with_slug_font_weights(
        self,
        text_system: graphics::CompositeTextSystem,
        font_id: graphics::FontId,
        bold_font_id: Option<graphics::FontId>,
        medium_font_id: Option<graphics::FontId>,
    ) -> Result<Self, MikuiError> {
        Ok(Self {
            inner: self.inner.with_slug_font_weights(
                text_system,
                font_id,
                bold_font_id,
                medium_font_id,
            )?,
        })
    }

    /// Supply the embedding host's own
    /// [`mikui_core::platform::PlatformHost`] implementation (#447) — e.g.
    /// an `arboard`-backed one — so a focused `TextField`'s Ctrl/Cmd+C/X/V
    /// reaches a real OS clipboard instead of staying a pure in-memory
    /// operation. Forwards to the wgpu backend's own
    /// `Mikui::with_platform_host`.
    ///
    /// wgpu-only, like [`Mikui::with_slug_font`]: the native winit
    /// keyboard-shortcut interception this seam feeds lives in
    /// `mikui-graphics`'s `WgpuApp` — `mikui-web`'s canvas path wires its own
    /// `PlatformHost` directly (`WebClipboardHost`), not through this
    /// facade.
    #[cfg(feature = "wgpu")]
    pub fn with_platform_host(
        self,
        host: std::rc::Rc<dyn mikui_core::platform::PlatformHost>,
    ) -> Self {
        Self {
            inner: self.inner.with_platform_host(host),
        }
    }

    /// Arm the F6 light/dark theme-toggle keybinding (#552) — forwards to
    /// the wgpu backend's own `Mikui::with_theme_toggle`. Pressing F6
    /// swaps the active theme between `WgpuTheme::default()` (light,
    /// #549) and `WgpuTheme::dark()`, the same catalog-sourced pair
    /// `examples/shadcn-parity`'s own `set_canvas_theme` toggle switches
    /// between on the web backend.
    ///
    /// wgpu-only, like [`Mikui::with_platform_host`]: the native winit
    /// keyboard-shortcut interception this seam feeds lives in
    /// `mikui-graphics`'s `WgpuApp` — there is no console/web equivalent to
    /// forward to.
    #[cfg(feature = "wgpu")]
    pub fn with_theme_toggle(self, enabled: bool) -> Self {
        Self {
            inner: self.inner.with_theme_toggle(enabled),
        }
    }

    /// Shared handle for a showcase's own visible theme-toggle button
    /// (#569) — forwards to the wgpu backend's own
    /// `Mikui::theme_toggle_flag`. Give the clone this returns to that
    /// button's `Button::on_press` handler (`move || flag.set(true)`); a
    /// plain `Fn()` has no `RuntimeCtx` to reach `WgpuApp::toggle_theme`
    /// through any other way. Call before `.run()` consumes `self`.
    ///
    /// wgpu-only, like [`Mikui::with_theme_toggle`]: there is no
    /// console/web equivalent to forward to.
    #[cfg(feature = "wgpu")]
    pub fn theme_toggle_flag(&self) -> std::rc::Rc<std::cell::Cell<bool>> {
        self.inner.theme_toggle_flag()
    }
}

/// Start a [`Mikui`] app — a free-function alternative to [`Mikui::new`]
/// (#566).
///
/// Returns the exact same `Mikui` builder [`Mikui::new`] does; the two are
/// interchangeable. `app()` exists because `mikui::app()?.child(...)` reads
/// as "start an application", whereas `Mikui::new()?.child(...)` reads as
/// "construct a generic value" — [`Mikui::new`] stays the primary
/// constructor, and this is purely an additive, more ergonomic alternative
/// entry point alongside it.
///
/// # Errors
///
/// Returns an [`MikuiError`] under the same conditions as [`Mikui::new`]:
/// if the backend fails to initialize, or if no backend feature is enabled.
///
/// # Examples
///
/// ```no_run
/// use mikui::prelude::*;
///
/// # fn main() -> Result<(), MikuiError> {
/// let app = mikui::app()?.child(Text::new("hello"));
/// app.run()?;
/// # Ok(())
/// # }
/// ```
#[cfg(not(any(
    all(feature = "web", feature = "console"),
    all(feature = "web", feature = "wgpu"),
    all(feature = "console", feature = "wgpu"),
)))]
#[deprecated(note = "use `mikui::Application::new`")]
#[allow(deprecated)] // returns the deprecated type
pub fn app() -> Result<Mikui, MikuiError> {
    Mikui::new()
}

/// Convert a `JsValue` from the web backend into a typed `MikuiError`.
///
/// On `wasm32` this hits the manual `From` impl on `MikuiError::JsValue`. On
/// native (the workspace's CI target) the cfg-gated variant isn't available,
/// so we fall back to a rendered string in `Rendering`. Either way, the
/// bridge never re-stringifies via `format!("{:?}", e)` on user-reachable
/// paths beyond this single translation layer.
#[cfg(all(feature = "web", not(any(feature = "console", feature = "wgpu"))))]
fn js_value_to_mikui_error(value: wasm_bindgen::JsValue) -> MikuiError {
    #[cfg(target_arch = "wasm32")]
    {
        MikuiError::from(value)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        MikuiError::rendering(format!("web backend error: {value:?}"))
    }
}

/// Run a showcase function with platform-specific error conversion.
///
/// `mikui::run!(create_ui, web)` returns `Result<(), wasm_bindgen::JsValue>`;
/// `mikui::run!(create_ui, console)` returns `std::io::Result<()>`.
#[deprecated(note = "use `mikui::run(view)` or `mikui::Application`")]
#[macro_export]
macro_rules! run {
    ($create_ui_fn:expr, web) => {{
        use wasm_bindgen::prelude::*;

        let app = match $create_ui_fn() {
            Ok(app) => app,
            Err(e) => {
                web_sys::console::log_1(&format!("Failed to create app: {}", e).into());
                return Err(wasm_bindgen::JsValue::from_str(&e.to_string()));
            }
        };

        match app.run() {
            Ok(()) => Ok(()),
            Err(e) => {
                web_sys::console::log_1(&format!("Failed to run app: {}", e).into());
                Err(wasm_bindgen::JsValue::from_str(&e.to_string()))
            }
        }
    }};

    ($create_ui_fn:expr, console) => {{
        let app = match $create_ui_fn() {
            Ok(app) => app,
            Err(e) => {
                eprintln!("Failed to create app: {}", e);
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    e.to_string(),
                ));
            }
        };

        match app.run() {
            Ok(()) => Ok(()),
            Err(e) => {
                eprintln!("Failed to run app: {}", e);
                Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    e.to_string(),
                ))
            }
        }
    }};

    ($create_ui_fn:expr, wgpu) => {{
        // Native wgpu arm: surfaces `MikuiError` via `Box<dyn Error>` so a
        // showcase binary's `main` can return the same type the native
        // example template uses.
        let app = match $create_ui_fn() {
            Ok(app) => app,
            Err(e) => {
                eprintln!("Failed to create app: {}", e);
                return Err(Box::<dyn std::error::Error>::from(e.to_string()));
            }
        };

        match app.run() {
            Ok(()) => Ok::<(), Box<dyn std::error::Error>>(()),
            Err(e) => {
                eprintln!("Failed to run app: {}", e);
                Err(Box::<dyn std::error::Error>::from(e.to_string()))
            }
        }
    }};
}

pub mod prelude {
    // These only exist when the one-backend invariant holds; on a conflicting
    // feature set they are gated out so the sole error is the top-level
    // `compile_error!` rather than an additional unresolved-import (E0432).
    #[cfg(not(any(
        all(feature = "web", feature = "console"),
        all(feature = "web", feature = "wgpu"),
        all(feature = "console", feature = "wgpu"),
    )))]
    #[allow(deprecated)] // still exported while deprecated
    pub use crate::app;
    #[cfg(not(any(
        all(feature = "web", feature = "console"),
        all(feature = "web", feature = "wgpu"),
        all(feature = "console", feature = "wgpu"),
    )))]
    pub use crate::application::{run, Application, Cx, Window};
    #[cfg(not(any(
        all(feature = "web", feature = "console"),
        all(feature = "web", feature = "wgpu"),
        all(feature = "console", feature = "wgpu"),
    )))]
    #[allow(deprecated)] // still exported while deprecated
    pub use crate::Mikui;
    pub use mikui_core::prelude::*;
    #[cfg(not(target_arch = "wasm32"))]
    pub use mikui_core::state::{spawn_blocking, Blocking, BlockingError, Stop};
    pub use mikui_core::state::{
        Panicked, Remote, Resource, ResourceError, Scope, State, StateError, Task, TaskError,
    };
}
