//! The application and its windows (ADR 0022).
//!
//! [`Application`] holds what every window shares and the windows declared on
//! it. [`Application::run_on`] runs them on a [`Platform`]. It delivers the
//! platform's events and does not interpret input.
//!
//! Not part of the prelude.

use std::cell::RefCell;
use std::ops::ControlFlow;
use std::rc::Rc;

use mikui_runtime::AppTree;

use crate::components::{lower_tree, Component, LowerToTree, LoweringRegistry, Mikui};
use crate::error::MikuiError;
use crate::geometry::Size;
use crate::interaction::InteractionState;
use crate::platform::{
    ApplicationState, Platform, PlatformEvent, WakeHandle, WindowId, WindowOptions,
};
use crate::theme::ThemeMode;

/// A window to open: its options and its content.
#[must_use]
#[derive(Default)]
pub struct Window {
    options: WindowOptions,
    children: Vec<Box<dyn Component>>,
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
}

impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Window")
            .field("options", &self.options)
            .field("children", &self.children.len())
            .finish()
    }
}

/// What all windows of one application share. There is one per application.
pub struct SharedState {
    registry: LoweringRegistry,
    appearance: ThemeMode,
    wake: Option<WakeHandle>,
    windows: Vec<WindowId>,
}

impl SharedState {
    /// The components the application can lower.
    pub fn registry(&self) -> &LoweringRegistry {
        &self.registry
    }

    /// Light, dark or the system's choice.
    pub fn appearance(&self) -> ThemeMode {
        self.appearance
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
}

impl RunningWindow {
    pub fn id(&self) -> WindowId {
        self.id
    }

    /// The options the window was created with.
    pub fn options(&self) -> &WindowOptions {
        &self.options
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

/// An application: the shared state and the declared windows.
#[must_use]
pub struct Application {
    shared: SharedState,
    windows: Vec<Window>,
}

impl Default for Application {
    fn default() -> Self {
        Self::new()
    }
}

impl Application {
    /// An application with the built-in components and no window.
    pub fn new() -> Self {
        Self {
            shared: SharedState {
                registry: LoweringRegistry::with_defaults(),
                appearance: ThemeMode::System,
                wake: None,
                windows: Vec::new(),
            },
            windows: Vec::new(),
        }
    }

    /// Register a component type for every window.
    pub fn register<T: LowerToTree + 'static>(mut self) -> Self {
        self.shared.registry.register::<T>();
        self
    }

    /// Declare a window.
    pub fn window(mut self, window: Window) -> Self {
        self.windows.push(window);
        self
    }

    pub fn shared(&self) -> &SharedState {
        &self.shared
    }

    /// The single window of a platform that has one, with its content lowered.
    ///
    /// Fails when the application has no window or several, or when a component
    /// type is not registered.
    pub fn into_single_window(mut self) -> Result<(WindowOptions, Mikui), MikuiError> {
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
        mut handler: impl FnMut(EventContext<'_>) + 'static,
    ) -> Result<(), MikuiError> {
        let Self {
            mut shared,
            windows,
        } = self;
        if windows.is_empty() {
            return Err(MikuiError::initialization("the application has no window"));
        }
        let mut pending = Vec::with_capacity(windows.len());
        for window in windows {
            let tree = lower_tree(&shared.registry, window.children).map_err(content_error)?;
            pending.push((window.options, tree));
        }

        let failure = Rc::new(RefCell::new(None));
        let reported = Rc::clone(&failure);
        let mut open: Vec<RunningWindow> = Vec::new();

        let state = ApplicationState::new(move |platform, event| {
            if event == PlatformEvent::Started {
                shared.wake = Some(platform.wake_handle());
                for (options, tree) in std::mem::take(&mut pending) {
                    match platform.create_window(&options) {
                        Ok(id) => {
                            let mut interaction = InteractionState::default();
                            interaction.bind(&tree);
                            shared.windows.push(id);
                            open.push(RunningWindow {
                                id,
                                options,
                                tree,
                                interaction,
                            });
                        }
                        Err(error) => {
                            shared.windows.clear();
                            for window in std::mem::take(&mut open) {
                                platform.close_window(window.id);
                            }
                            *reported.borrow_mut() = Some(error);
                            return ControlFlow::Break(());
                        }
                    }
                }
            }

            let named = match &event {
                PlatformEvent::CloseRequested(window)
                | PlatformEvent::Resized { window, .. }
                | PlatformEvent::Input { window, .. } => Some(*window),
                _ => None,
            };
            let index = match named {
                Some(id) => match open.iter().position(|window| window.id == id) {
                    Some(index) => Some(index),
                    None => return ControlFlow::Continue(()),
                },
                None => None,
            };
            handler(EventContext {
                platform: &mut *platform,
                shared: &mut shared,
                event: &event,
                windows: Windows {
                    named: index.is_some(),
                    open: match index {
                        Some(index) => std::slice::from_mut(&mut open[index]),
                        None => &mut open,
                    },
                },
            });

            if let (PlatformEvent::CloseRequested(_), Some(index)) = (&event, index) {
                // Out of the list before it drops: its callbacks may run code.
                let window = open.remove(index);
                shared.windows.retain(|&id| id != window.id);
                platform.close_window(window.id);
                drop(window);
                if open.is_empty() {
                    return ControlFlow::Break(());
                }
            }
            ControlFlow::Continue(())
        });

        let result = platform.run(state);
        if let Some(error) = failure.borrow_mut().take() {
            return Err(error.into());
        }
        Ok(result?)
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
