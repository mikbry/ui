//! [`Application`], [`Window`] and [`run`] on today's renderers, each behind
//! its existing entry point (ADR 0022).

use std::future::Future;

use mikui_core::application::Application as CoreApplication;
pub use mikui_core::application::{Cx, Window};
use mikui_core::components::Component;
use mikui_core::error::MikuiError;
use mikui_core::state::{Resource, State, Task};
use mikui_core::theme::ThemeMode;

/// An application and its windows.
///
/// For now [`run`](Application::run) takes exactly one window. Only the
/// Graphics renderer on winit runs views, states, resources and tasks.
///
/// ```no_run
/// use mikui::prelude::*;
///
/// # fn main() -> Result<(), MikuiError> {
/// Application::new()?
///     .window(Window::new().title("Hello").child(Text::new("Hello")))
///     .run()
/// # }
/// ```
#[must_use]
#[derive(Debug)]
pub struct Application {
    inner: CoreApplication,
    /// How many windows were declared; the core does not tell.
    windows: usize,
    /// Only the Graphics renderer reads it.
    #[cfg_attr(not(feature = "wgpu"), allow(dead_code))]
    language: Option<String>,
    /// Kept for the entry point that gets the window without the core's
    /// application.
    #[cfg_attr(not(feature = "wgpu"), allow(dead_code))]
    appearance: ThemeMode,
}

impl Application {
    /// An application for the renderer selected by Cargo features.
    ///
    /// # Errors
    ///
    /// No renderer feature is enabled.
    pub fn new() -> Result<Self, MikuiError> {
        #[cfg(not(any(feature = "web", feature = "console", feature = "wgpu")))]
        {
            Err(MikuiError::initialization(crate::NO_RENDERER))
        }
        #[cfg(any(feature = "web", feature = "console", feature = "wgpu"))]
        {
            let inner = CoreApplication::new();
            #[cfg(feature = "console")]
            let inner = inner.register::<mikui_console::ConsoleResizable>();
            #[cfg(all(feature = "wgpu", not(target_arch = "wasm32")))]
            let inner = inner.register::<mikui_graphics::sidebar::WgpuSidebar>();
            Ok(Self {
                inner,
                windows: 0,
                language: None,
                appearance: ThemeMode::System,
            })
        }
    }

    /// A state of the application, freed when it ends.
    ///
    /// Only the Graphics renderer on winit serves states so far: elsewhere
    /// [`run`](Application::run) returns an error for an application that has
    /// one.
    #[track_caller]
    pub fn state<T: 'static>(&self, value: T) -> State<T> {
        self.inner.state(value)
    }

    /// Data that the application loads by itself; see
    /// [`mikui_core::application::Application::resource`].
    ///
    /// [`run`](Application::run) refuses it where it refuses a
    /// [`state`](Application::state).
    #[track_caller]
    pub fn resource<T, E, F>(&self, load: impl Fn() -> F + 'static) -> Resource<T, E>
    where
        T: 'static,
        E: 'static,
        F: Future<Output = Result<T, E>> + 'static,
    {
        self.inner.resource(load)
    }

    /// Run `future` while the application runs; see
    /// [`mikui_core::state::Scope::spawn`].
    ///
    /// [`run`](Application::run) refuses an application with a task where it
    /// refuses a [`state`](Application::state).
    pub fn spawn(&self, future: impl Future<Output = ()> + 'static) -> Task {
        self.inner.spawn(future)
    }

    /// Run `future` under a name; see
    /// [`mikui_core::state::Scope::spawn_named`].
    ///
    /// [`run`](Application::run) refuses it where it refuses a
    /// [`spawn`](Application::spawn).
    pub fn spawn_named(
        &self,
        name: impl Into<String>,
        future: impl Future<Output = ()> + 'static,
    ) -> Task {
        self.inner.spawn_named(name, future)
    }

    /// Be told when the graphics device was lost and no other can be had; see
    /// [`mikui_core::application::Application::on_graphics_lost`].
    ///
    /// Only the Graphics renderer calls it. The handler may change states.
    pub fn on_graphics_lost(mut self, handler: impl FnMut(&str) + 'static) -> Self {
        self.inner = self.inner.on_graphics_lost(handler);
        self
    }

    /// Declare a window.
    ///
    /// Its title and size are honoured by the Graphics renderer. The Web
    /// renderer sets `document.title` from a given title and leaves the size
    /// to the page. On the Console renderer neither has an effect yet.
    pub fn window(mut self, window: Window) -> Self {
        self.inner = self.inner.window(window);
        self.windows += 1;
        self
    }

    /// The application's language (BCP 47, such as `"ja"`). It picks the
    /// shapes of Chinese characters in fonts of the system, unless the text's
    /// own characters name a language; the system's language is used without
    /// it. Only the Graphics renderer uses it, and it is one setting for the
    /// process.
    pub fn language(mut self, language: impl Into<String>) -> Self {
        self.language = Some(language.into());
        self
    }

    /// Light, dark or the system's choice, which is the default. Only the
    /// Graphics renderer uses it so far.
    pub fn appearance(mut self, mode: ThemeMode) -> Self {
        self.appearance = mode;
        self.inner = self.inner.appearance(mode);
        self
    }

    /// Run the application.
    ///
    /// Returns as the selected renderer does: Graphics when the window closes,
    /// Web once mounted, Console when the session ends.
    ///
    /// # Errors
    ///
    /// The application has no window or more than one, a component type is not
    /// registered, or the renderer fails. Only the Graphics renderer on winit
    /// runs views and serves states, resources and tasks so far; elsewhere an
    /// application that has one of them is refused.
    pub fn run(self) -> Result<(), MikuiError> {
        #[cfg(feature = "console")]
        {
            self.prepare()?.run()?;
            Ok(())
        }
        #[cfg(feature = "web")]
        {
            self.prepare()?
                .run()
                .map_err(crate::js_value_to_mikui_error)
        }
        #[cfg(feature = "wgpu")]
        {
            // Refused here, before the platform opens anything.
            if self.windows != 1 {
                return Err(MikuiError::initialization(format!(
                    "this platform takes exactly one window; the application has {}",
                    self.windows
                )));
            }
            if let Some(language) = &self.language {
                mikui_graphics::set_default_language(language);
            }
            if mikui_graphics::runs_on_winit()? {
                return mikui_graphics::run_application(self.inner);
            }
            self.prepare()?.run()
        }
        #[cfg(not(any(feature = "web", feature = "console", feature = "wgpu")))]
        {
            self.inner.into_single_window()?;
            Err(MikuiError::initialization(crate::NO_RENDERER))
        }
    }

    /// The renderer's entry point for the single window, not yet running.
    #[cfg(feature = "console")]
    fn prepare(self) -> Result<mikui_console::prelude::Mikui, MikuiError> {
        let (_, core) = self.inner.into_single_window()?;
        Ok(mikui_console::prelude::Mikui::from_core(core)?)
    }

    #[cfg(feature = "web")]
    fn prepare(self) -> Result<mikui_web::prelude::Mikui, MikuiError> {
        let (options, core) = self.inner.into_single_window()?;
        let app =
            mikui_web::prelude::Mikui::from_core(core).map_err(crate::js_value_to_mikui_error)?;
        Ok(if options.title.is_empty() {
            app
        } else {
            app.with_window_title(options.title)
        })
    }

    #[cfg(feature = "wgpu")]
    fn prepare(mut self) -> Result<mikui_graphics::prelude::Mikui, MikuiError> {
        let graphics_lost = self.inner.take_graphics_lost();
        let (options, core) = self.inner.into_single_window()?;
        let mut app = mikui_graphics::prelude::Mikui::from_core(core)?;
        if let Some(handler) = graphics_lost {
            app = app.on_graphics_lost(handler);
        }
        if !options.title.is_empty() {
            app = app.with_window_title(options.title);
        }
        if let Some(size) = options.size {
            app = app.with_window_size(mikui_graphics::Size::new(size.width, size.height));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            app = app.with_theme_mode(self.appearance);
        }
        Ok(app)
    }
}

/// What [`run`] takes: a component, or a view function. `Marker` only keeps
/// the two implementations apart.
#[diagnostic::on_unimplemented(
    message = "`mikui::run` takes a component or a view function, not `{Self}`",
    label = "neither a component nor a `fn(Cx) -> impl Component`",
    note = "a view function takes a `Cx` and returns a component; write the type of a closure's \
            argument, as in `|cx: Cx|`"
)]
pub trait IntoWindow<Marker> {
    fn into_window(self) -> Window;
}

/// Marks the [`IntoWindow`] of a component.
pub struct OfComponent;

/// Marks the [`IntoWindow`] of a view function that returns a `C`.
pub struct OfView<C>(std::marker::PhantomData<C>);

impl<C: Component + 'static> IntoWindow<OfComponent> for C {
    fn into_window(self) -> Window {
        Window::new().child(self)
    }
}

impl<C: Component, F: Fn(Cx) -> C + 'static> IntoWindow<OfView<C>> for F {
    fn into_window(self) -> Window {
        Window::new().view(self)
    }
}

/// Run `view` in one window: the short form of [`Application`].
///
/// `view` is a component, or a view function as [`Window::view`] takes it.
/// Write the type of the argument of a closure: `|cx: Cx|`.
///
/// ```no_run
/// use mikui::prelude::*;
///
/// # fn main() -> Result<(), MikuiError> {
/// mikui::run(Text::new("Hello"))
/// # }
/// ```
///
/// # Errors
///
/// As [`Application::new`] and [`Application::run`]. Only the Graphics
/// renderer on winit runs views so far; elsewhere a view function gives an
/// error.
///
/// ```compile_fail,E0277
/// mikui::run(5);
/// ```
pub fn run<Marker>(view: impl IntoWindow<Marker>) -> Result<(), MikuiError> {
    Application::new()?.window(view.into_window()).run()
}

#[cfg(all(test, any(feature = "web", feature = "console", feature = "wgpu")))]
mod tests {
    use super::*;
    use mikui_core::components::Text;

    fn app(windows: usize) -> Application {
        (0..windows).fold(Application::new().expect("renderer"), |app, _| {
            app.window(Window::new().child(Text::new("hello")))
        })
    }

    /// Returns before anything opens, so it is safe to call here.
    fn assert_refused(windows: usize) {
        let error = app(windows).run().expect_err("not one window").to_string();
        assert!(error.contains(&format!("has {windows}")), "{error}");
    }

    #[test]
    fn the_appearance_reaches_the_core() {
        use mikui_core::platform::{PlatformEvent, TestPlatform, WindowId};

        for (app, expected) in [
            (app(1), ThemeMode::System),
            (app(1).appearance(ThemeMode::Dark), ThemeMode::Dark),
        ] {
            let mut platform = TestPlatform::new();
            platform.push_event(PlatformEvent::CloseRequested(WindowId::new(1)));
            let seen = std::rc::Rc::new(std::cell::Cell::new(None));
            let told = std::rc::Rc::clone(&seen);
            app.inner
                .run_on(&mut platform, move |context| {
                    told.set(Some(context.shared.appearance()));
                })
                .expect("run");
            assert_eq!(seen.get(), Some(expected));
        }
    }

    /// The entry point without the core's application has it too.
    #[cfg(all(feature = "wgpu", not(target_arch = "wasm32")))]
    #[test]
    fn the_appearance_reaches_the_graphics_app() {
        for mode in [ThemeMode::Light, ThemeMode::Dark, ThemeMode::System] {
            let app = app(1).appearance(mode).prepare().expect("one window");
            assert_eq!(app.into_app().theme_mode(), mode);
        }
    }

    #[test]
    fn no_window_is_refused() {
        assert_refused(0);
    }

    #[test]
    fn two_windows_are_refused() {
        assert_refused(2);
    }

    #[cfg(any(feature = "console", feature = "wgpu"))]
    #[test]
    fn one_window_is_accepted() {
        assert!(app(1).prepare().is_ok());
    }

    /// The Graphics app `window` becomes, with its title as `Debug` shows it.
    #[cfg(feature = "wgpu")]
    fn graphics_app(window: Window) -> (mikui_graphics::Size, String) {
        let app = Application::new()
            .expect("renderer")
            .window(window)
            .prepare()
            .expect("one window")
            .into_app();
        (app.scene().viewport, format!("{app:?}"))
    }

    #[cfg(feature = "wgpu")]
    #[test]
    fn title_and_size_reach_the_graphics_app() {
        use mikui_core::geometry::Size;

        let (viewport, debug) =
            graphics_app(Window::new().title("Hello").size(Size::new(320.0, 200.0)));
        assert_eq!(viewport, mikui_graphics::Size::new(320.0, 200.0));
        assert!(debug.contains(r#"window_title: "Hello""#), "{debug}");
    }

    #[cfg(feature = "wgpu")]
    #[test]
    fn a_window_without_title_or_size_keeps_the_graphics_defaults() {
        let (viewport, debug) = graphics_app(Window::new());
        assert_eq!(viewport, mikui_graphics::Size::new(1280.0, 720.0));
        assert!(debug.contains(r#"window_title: "mikui""#), "{debug}");
    }

    #[cfg(all(feature = "wgpu", not(target_arch = "wasm32")))]
    #[test]
    fn a_graphics_sidebar_lowers_direct_and_nested() {
        use mikui_core::components::View;
        use mikui_graphics::sidebar::WgpuSidebar;

        let sidebar = || WgpuSidebar::new("Navigation", Text::new("a"), Text::new("b"));
        for window in [
            Window::new().child(sidebar()),
            Window::new().child(View::new().child(sidebar())),
        ] {
            let app = Application::new().expect("renderer").window(window);
            assert!(app.prepare().is_ok());
        }
    }

    #[cfg(feature = "console")]
    fn resizable() -> mikui_console::ConsoleResizable {
        use mikui_core::headless::{PanelLimits, Resizable, ResizableOrientation};

        let limits = PanelLimits {
            min: 10.0,
            max: 90.0,
        };
        let model = Resizable::new(ResizableOrientation::Horizontal, 50.0, limits, limits)
            .expect("valid shares");
        mikui_console::ConsoleResizable::new(model, 4, Text::new("a"), Text::new("b"))
    }

    #[cfg(feature = "console")]
    #[test]
    fn a_console_resizable_lowers_direct_and_nested() {
        use mikui_core::components::View;

        for window in [
            Window::new().child(resizable()),
            Window::new().child(View::new().child(resizable())),
        ] {
            let app = Application::new().expect("renderer").window(window);
            assert!(app.prepare().is_ok());
        }
    }

    #[cfg(feature = "console")]
    #[test]
    fn an_unregistered_component_is_an_error() {
        use mikui_core::components::View;

        struct Unregistered;
        impl Component for Unregistered {}

        let result = Application::new()
            .expect("renderer")
            .window(Window::new().child(View::new().child(Unregistered)))
            .run();
        assert!(matches!(result, Err(MikuiError::Initialization(_))));
    }
}
