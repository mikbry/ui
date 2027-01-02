//! The application and its windows (ADR 0022).
//!
//! [`Application`] holds what every window shares and the windows declared on
//! it. [`Application::run_on`] runs them on a [`Platform`]. It delivers the
//! platform's events and does not interpret input. It also runs the
//! application's tasks ([`crate::state`]) and, after each wake, the views whose
//! states changed ([`Window::view`]). A host may have a window's views wait for
//! its next redraw ([`RunningWindow::wait_for_redraw`]).
//!
//! Not part of the prelude.

use std::cell::RefCell;
use std::future::Future;
use std::ops::ControlFlow;
use std::rc::Rc;

use mikui_runtime::{ActionId, ActionValue, AppTree, NodeId, RuntimeCtx, TextSmoothing};

use crate::components::{lower_tree, Component, LowerToTree, LoweringRegistry, Mikui};
use crate::error::MikuiError;
use crate::geometry::Size;
use crate::interaction::InteractionState;
use crate::platform::{
    ApplicationState, Platform, PlatformError, PlatformEvent, WakeHandle, WindowId, WindowOptions,
};
use crate::state::engine::{contain, discard, enter, find, Key};
use crate::state::resource;
use crate::state::{expect, Engine, Limits, Resource, Scope, State, Task};
use crate::theme::ThemeMode;
use crate::views::{self, Build};

pub use crate::views::{Cx, ViewError};

/// A window to open: its options and its content.
#[must_use]
#[derive(Default)]
pub struct Window {
    options: WindowOptions,
    children: Vec<Box<dyn Component>>,
    view: Option<Build>,
}

impl Window {
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the title. An empty title counts as not given.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.options.title = title.into();
        self
    }

    /// Set the content size in logical pixels.
    pub fn size(mut self, size: Size) -> Self {
        self.options.size = Some(size);
        self
    }

    /// Append a component. It is lowered when the application runs.
    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }

    /// Set the content to a view: a function that runs again after a state it
    /// read has changed. Only what differs changes on screen. A window has
    /// children or a view, not both.
    ///
    /// Views run where [`Application::run_on`] runs the application, as in the
    /// native windows of the Graphics renderer. The Web and Console renderers
    /// refuse them.
    pub fn view<C: Component>(mut self, view: impl Fn(Cx) -> C + 'static) -> Self {
        self.view = Some(Rc::new(move |cx| Box::new(view(cx))));
        self
    }

    fn check(&self) -> Result<(), MikuiError> {
        if self.view.is_some() && !self.children.is_empty() {
            return Err(MikuiError::initialization(
                "a window has children or a view, not both",
            ));
        }
        Ok(())
    }
}

impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Window")
            .field("options", &self.options)
            .field("children", &self.children.len())
            .field("view", &self.view.is_some())
            .finish()
    }
}

/// What all windows of one application share. There is one per application.
pub struct SharedState {
    registry: LoweringRegistry,
    appearance: ThemeMode,
    text_smoothing: TextSmoothing,
    wake: Option<WakeHandle>,
    windows: Vec<WindowId>,
    scope: Scope,
}

impl SharedState {
    /// The application's root owner: its states and tasks end with it.
    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// The components the application can lower.
    pub fn registry(&self) -> &LoweringRegistry {
        &self.registry
    }

    /// Light, dark or the system's choice.
    pub fn appearance(&self) -> ThemeMode {
        self.appearance
    }

    /// How heavy text is drawn.
    pub fn text_smoothing(&self) -> TextSmoothing {
        self.text_smoothing
    }

    pub fn set_appearance(&mut self, appearance: ThemeMode) {
        self.appearance = appearance;
    }

    /// Wakes the event loop from any thread; `None` before it runs.
    pub fn wake_handle(&self) -> Option<&WakeHandle> {
        self.wake.as_ref()
    }

    /// The open windows, in the order they were declared.
    pub fn window_ids(&self) -> &[WindowId] {
        &self.windows
    }
}

impl std::fmt::Debug for SharedState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedState")
            .field("appearance", &self.appearance)
            .field("windows", &self.windows)
            .finish_non_exhaustive()
    }
}

/// An open window and the state that belongs to it alone.
pub struct RunningWindow {
    id: WindowId,
    options: WindowOptions,
    /// The retained tree.
    pub tree: AppTree,
    /// Focus, hover, scroll and text-gesture state, bound to [`Self::tree`].
    pub interaction: InteractionState,
    scope: Scope,
    pub(crate) view: Option<Key>,
    pub(crate) errors: Vec<ViewError>,
    pub(crate) wait: Wait,
}

/// Whether a window's views wait for its next redraw.
#[derive(Default)]
pub(crate) struct Wait {
    pub(crate) on: bool,
    /// A view is due and was kept.
    pub(crate) held: bool,
    /// A view has run since [`RunningWindow::take_views_ran`].
    pub(crate) ran: bool,
}

impl RunningWindow {
    pub fn id(&self) -> WindowId {
        self.id
    }

    /// The options the window was created with.
    pub fn options(&self) -> &WindowOptions {
        &self.options
    }

    /// The window's own owner, closed when the window closes.
    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// Make this window's views wait for its next [`PlatformEvent::Redraw`],
    /// so that they run once for a frame however often the loop wakes. A view
    /// that becomes due then stays due, without waking the loop again. At the
    /// redraw it runs before the handler, and the window waits no more.
    ///
    /// States, tasks and resources go on as before, and so do other windows.
    /// A redraw may never come, so a host that calls this also has to call
    /// [`release_views`](Self::release_views) after a time of its own.
    ///
    /// Returns `false`, and does nothing, for a window without a view.
    pub fn wait_for_redraw(&mut self) -> bool {
        self.wait.on = self.view.is_some();
        self.wait.on
    }

    /// Whether a view is due and waits for the redraw.
    pub fn views_waiting(&self) -> bool {
        self.wait.held
    }

    /// Stop waiting without a redraw. Returns `true` when a view was waiting:
    /// wake the loop then, so that it runs.
    pub fn release_views(&mut self) -> bool {
        self.wait.on = false;
        std::mem::take(&mut self.wait.held)
    }

    /// Whether a view of this window has run again since the last call.
    pub fn take_views_ran(&mut self) -> bool {
        std::mem::take(&mut self.wait.ran)
    }

    /// What went wrong in this window's views since the last call, oldest
    /// first. Only the latest ones are kept.
    pub fn take_errors(&mut self) -> Vec<ViewError> {
        std::mem::take(&mut self.errors)
    }

    /// Fire the action of a press on `node`. In a window with a view, a
    /// handler that panics ends the component that holds `node`, and the panic
    /// is reported; [`AppTree::fire_action`] lets it pass.
    pub fn fire_action(&mut self, node: NodeId, action: ActionId) -> RuntimeCtx {
        self.fire(node, |tree| tree.fire_action(action))
    }

    /// [`fire_action`](Self::fire_action) with a value for the handler.
    pub fn fire_action_with(
        &mut self,
        node: NodeId,
        action: ActionId,
        value: ActionValue,
    ) -> RuntimeCtx {
        self.fire(node, |tree| tree.fire_action_with(action, value))
    }

    fn fire(&mut self, node: NodeId, fire: impl FnOnce(&mut AppTree) -> RuntimeCtx) -> RuntimeCtx {
        let engine = find(self.scope.application());
        let (Some(engine), Some(_)) = (engine, self.view) else {
            return fire(&mut self.tree);
        };
        let _current = enter(self.scope.application());
        contain(|| fire(&mut self.tree)).unwrap_or_else(|message| {
            views::end_at(&engine, self, node, message);
            RuntimeCtx::default()
        })
    }

    /// Drop the tree, whose callbacks may use states, then close the owner.
    fn close(self) {
        discard(self.tree);
        discard(self.interaction);
        self.scope.close();
    }
}

impl std::fmt::Debug for RunningWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunningWindow")
            .field("id", &self.id)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

/// The windows one event gives access to.
#[derive(Debug)]
pub struct Windows<'a> {
    // Only the named window when the event names one, else every open window.
    open: &'a mut [RunningWindow],
    named: bool,
}

impl Windows<'_> {
    /// The window the event names; `None` for an application-wide event.
    pub fn current(&mut self) -> Option<&mut RunningWindow> {
        if self.named {
            self.open.first_mut()
        } else {
            None
        }
    }

    /// An open window by id. An event that names a window reaches only that one.
    pub fn get_mut(&mut self, id: WindowId) -> Option<&mut RunningWindow> {
        self.open.iter_mut().find(|window| window.id == id)
    }
}

/// What the handler of [`Application::run_on`] is given for one event.
pub struct EventContext<'a> {
    pub platform: &'a mut dyn Platform,
    pub shared: &'a mut SharedState,
    pub event: &'a PlatformEvent,
    pub windows: Windows<'a>,
}

/// Told why no graphics device can be had.
type GraphicsLost = Box<dyn FnMut(&str)>;

/// An application: the shared state and the declared windows.
#[must_use]
pub struct Application {
    shared: SharedState,
    windows: Vec<Window>,
    graphics_lost: Option<GraphicsLost>,
    // Last: components that were never lowered are dropped before it.
    engine: Engine,
}

impl Default for Application {
    fn default() -> Self {
        Self::new()
    }
}

impl Application {
    /// An application with the built-in components and no window.
    pub fn new() -> Self {
        Self::with_limits(Limits::default())
    }

    /// [`new`](Self::new) with other limits of the changes sent from other
    /// threads. Provisional, as [`Limits`] is.
    pub fn with_limits(limits: Limits) -> Self {
        let engine = Engine::with_limits(limits);
        Self {
            shared: SharedState {
                registry: LoweringRegistry::with_defaults(),
                appearance: ThemeMode::System,
                text_smoothing: TextSmoothing::Auto,
                wake: None,
                windows: Vec::new(),
                scope: engine.scope(),
            },
            windows: Vec::new(),
            graphics_lost: None,
            engine,
        }
    }

    /// The application's root owner.
    pub fn scope(&self) -> Scope {
        self.shared.scope
    }

    /// Light, dark or the system's choice, which is the default. Only the
    /// Graphics renderer uses it so far.
    pub fn appearance(mut self, mode: ThemeMode) -> Self {
        self.shared.appearance = mode;
        self
    }

    /// How heavy text is drawn; [`TextSmoothing::Auto`] is the default. Only
    /// the Graphics renderer uses it. A part of the application says otherwise
    /// with the class `antialiased` or `subpixel-antialiased`.
    pub fn text_smoothing(mut self, smoothing: TextSmoothing) -> Self {
        self.shared.text_smoothing = smoothing;
        self
    }

    /// Data that the application loads by itself, as
    /// [`Cx::resource`] does for a view. The load starts when the loop runs and
    /// ends with the application; it goes on when a window closes. Until then
    /// [`loading`](Resource::loading) is true. Every view that reads it runs
    /// again when it changes.
    #[track_caller]
    pub fn resource<T, E, F>(&self, load: impl Fn() -> F + 'static) -> Resource<T, E>
    where
        T: 'static,
        E: 'static,
        F: Future<Output = Result<T, E>> + 'static,
    {
        let scope = self.scope();
        expect(resource::of_owner(self.engine.inner(), scope.key(), load))
    }

    /// A state of the application, freed when it ends.
    #[track_caller]
    pub fn state<T: 'static>(&self, value: T) -> State<T> {
        self.scope().state(value)
    }

    /// Run `future` while the application runs; see [`Scope::spawn`].
    pub fn spawn(&self, future: impl Future<Output = ()> + 'static) -> Task {
        self.scope().spawn(future)
    }

    /// Run `future` under a name; see [`Scope::spawn_named`].
    pub fn spawn_named(
        &self,
        name: impl Into<String>,
        future: impl Future<Output = ()> + 'static,
    ) -> Task {
        self.scope().spawn_named(name, future)
    }

    /// Register a component type for every window.
    pub fn register<T: LowerToTree + 'static>(mut self) -> Self {
        self.shared.registry.register::<T>();
        self
    }

    /// Be told when the graphics device of the application was lost and no
    /// other can be had, or a new one cannot serve a window. `handler` gets the
    /// reason, once, and may change states.
    ///
    /// Only a renderer with a graphics device calls it: the Graphics renderer
    /// in a native window, on winit and on the owned AppKit window. The window
    /// stays open with its last picture, and opening a new window tries again.
    /// Without a handler one line goes to stderr. The Console and DOM renderers
    /// never call it; the browser canvas has an event of its own.
    pub fn on_graphics_lost(mut self, handler: impl FnMut(&str) + 'static) -> Self {
        self.graphics_lost = Some(Box::new(handler));
        self
    }

    /// The handler of [`on_graphics_lost`](Self::on_graphics_lost), for the
    /// renderer that runs the application.
    #[doc(hidden)]
    pub fn take_graphics_lost(&mut self) -> Option<GraphicsLost> {
        self.graphics_lost.take()
    }

    /// Declare a window.
    pub fn window(mut self, window: Window) -> Self {
        self.windows.push(window);
        self
    }

    pub fn shared(&self) -> &SharedState {
        &self.shared
    }

    /// The single window of a platform that has one, with its content lowered,
    /// for a renderer without a loop that runs views: Web and Console.
    ///
    /// Fails when the application has no window or several, when a component
    /// type is not registered, or when it has a view, a state, a resource or a
    /// task, which this path has no loop to serve.
    pub fn into_single_window(mut self) -> Result<(WindowOptions, Mikui), MikuiError> {
        if self.windows.iter().any(|window| window.view.is_some()) {
            return Err(MikuiError::initialization(
                "this platform has no loop to run a view again; run the application with run_on",
            ));
        }
        if !self.engine.is_empty() {
            return Err(MikuiError::initialization(
                "this platform has no loop for states, resources and tasks; run the application \
                 with run_on",
            ));
        }
        let count = self.windows.len();
        let window = match self.windows.pop() {
            Some(window) if count == 1 => window,
            _ => {
                return Err(MikuiError::initialization(format!(
                    "this platform takes exactly one window; the application has {count}"
                )))
            }
        };
        let core =
            Mikui::from_registry(self.shared.registry, window.children).map_err(content_error)?;
        Ok((window.options, core))
    }

    /// Run the application on `platform`.
    ///
    /// The windows are created at [`PlatformEvent::Started`], in declared order.
    /// `handler` then gets every event, `Started` included; events for windows
    /// that are not open are dropped. A window closes after the handler returns
    /// from its [`PlatformEvent::CloseRequested`], and the loop ends with the
    /// last one. On a platform whose `run` returns at once, a later failure to
    /// create a window is not returned.
    ///
    /// # Errors
    ///
    /// No window, a component type that is not registered, a window the
    /// platform cannot create, or a failure of the platform's loop.
    pub fn run_on(
        self,
        platform: &mut dyn Platform,
        handler: impl FnMut(EventContext<'_>) + 'static,
    ) -> Result<(), MikuiError> {
        let Self {
            shared,
            windows,
            graphics_lost: _,
            engine,
        } = self;
        let mut running = Running {
            open: Vec::new(),
            pending: Vec::with_capacity(windows.len()),
            handler: Some(handler),
            shared,
            engine,
        };
        if windows.is_empty() {
            return Err(MikuiError::initialization("the application has no window"));
        }
        running.lower(windows)?;

        let failure = Rc::new(RefCell::new(None));
        let reported = Rc::clone(&failure);
        let state = ApplicationState::new(move |platform, event| {
            running.deliver(platform, event).unwrap_or_else(|error| {
                *reported.borrow_mut() = Some(error);
                ControlFlow::Break(())
            })
        });

        let result = platform.run(state);
        if let Some(error) = failure.borrow_mut().take() {
            return Err(error.into());
        }
        Ok(result?)
    }
}

/// A window whose content is built and that is not created yet.
struct Pending {
    options: WindowOptions,
    tree: AppTree,
    scope: Scope,
    view: Option<Key>,
    errors: Vec<ViewError>,
}

/// What the loop owns. Dropping it closes every window, then the application.
struct Running<H> {
    open: Vec<RunningWindow>,
    pending: Vec<Pending>,
    handler: Option<H>,
    shared: SharedState,
    engine: Engine,
}

impl<H: FnMut(EventContext<'_>)> Running<H> {
    fn lower(&mut self, windows: Vec<Window>) -> Result<(), MikuiError> {
        let _current = enter(self.engine.id());
        windows.iter().try_for_each(Window::check)?;
        for window in windows {
            let scope = self.shared.scope.child();
            let mut pending = Pending {
                options: window.options,
                tree: lower_tree(&self.shared.registry, window.children).map_err(content_error)?,
                scope,
                view: None,
                errors: Vec::new(),
            };
            if let Some(build) = window.view {
                let engine = self.engine.inner();
                let view = views::declare_main(engine, scope, build);
                pending.view = Some(view);
                views::run_view(
                    engine,
                    &self.shared.registry,
                    &mut pending.tree,
                    view,
                    &mut pending.errors,
                )
                .1
                .map_err(|error| MikuiError::initialization(format!("window content: {error}")))?;
            }
            self.pending.push(pending);
        }
        Ok(())
    }

    /// Create the declared windows. On a failure, close those already made.
    fn start(&mut self, platform: &mut dyn Platform) -> Result<(), PlatformError> {
        let wake = platform.wake_handle();
        self.engine.attach(wake.clone());
        self.shared.wake = Some(wake);
        for pending in std::mem::take(&mut self.pending) {
            let Pending {
                options,
                tree,
                scope,
                view,
                errors,
            } = pending;
            match platform.create_window(&options) {
                Ok(id) => {
                    let mut interaction = InteractionState::default();
                    interaction.bind(&tree);
                    self.shared.windows.push(id);
                    self.open.push(RunningWindow {
                        id,
                        options,
                        tree,
                        interaction,
                        scope,
                        view,
                        errors,
                        wait: Wait::default(),
                    });
                }
                Err(error) => {
                    self.shared.windows.clear();
                    for window in std::mem::take(&mut self.open) {
                        platform.close_window(window.id);
                        window.close();
                    }
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    fn deliver(
        &mut self,
        platform: &mut dyn Platform,
        event: PlatformEvent,
    ) -> Result<ControlFlow<()>, PlatformError> {
        let _current = enter(self.engine.id());
        if event == PlatformEvent::Started {
            self.start(platform)?;
        }
        // Before the handler, so that it sees the changed states.
        if event == PlatformEvent::Wake {
            self.engine.turn();
            views::run_due(self.engine.inner(), &self.shared.registry, &mut self.open);
        }
        // What waited for this frame runs before the handler draws it.
        if let PlatformEvent::Redraw(id) = event {
            let waiting = self.open.iter_mut().find(|w| w.id == id && w.wait.on);
            if waiting.is_some_and(RunningWindow::release_views) {
                views::run_due(self.engine.inner(), &self.shared.registry, &mut self.open);
            }
        }

        let named = match &event {
            PlatformEvent::CloseRequested(window)
            | PlatformEvent::Redraw(window)
            | PlatformEvent::Native(window)
            | PlatformEvent::Resized { window, .. }
            | PlatformEvent::Input { window, .. }
            | PlatformEvent::Composition { window, .. } => Some(*window),
            _ => None,
        };
        let open = &mut self.open;
        let index = match named {
            Some(id) => match open.iter().position(|window| window.id == id) {
                Some(index) => Some(index),
                None => return Ok(ControlFlow::Continue(())),
            },
            None => None,
        };
        if let Some(handler) = &mut self.handler {
            handler(EventContext {
                platform: &mut *platform,
                shared: &mut self.shared,
                event: &event,
                windows: Windows {
                    named: index.is_some(),
                    open: match index {
                        Some(index) => std::slice::from_mut(&mut open[index]),
                        None => open,
                    },
                },
            });
        }

        if let (PlatformEvent::CloseRequested(_), Some(index)) = (&event, index) {
            // Out of the list before it drops: its callbacks may run code.
            let window = open.remove(index);
            self.shared.windows.retain(|&id| id != window.id);
            platform.close_window(window.id);
            window.close();
            if open.is_empty() {
                return Ok(ControlFlow::Break(()));
            }
        }
        Ok(ControlFlow::Continue(()))
    }
}

impl<H> Drop for Running<H> {
    fn drop(&mut self) {
        let _current = enter(self.engine.id());
        for window in self.open.drain(..) {
            window.close();
        }
        for pending in self.pending.drain(..) {
            discard(pending.tree);
        }
        // What the handler captured may use states too.
        discard(self.handler.take());
        self.engine.close();
    }
}

impl std::fmt::Debug for Application {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Application")
            .field("shared", &self.shared)
            .field("windows", &self.windows)
            .finish()
    }
}

fn content_error(error: mikui_runtime::ClassParseError) -> MikuiError {
    MikuiError::initialization(format!("window content: {error}"))
}
