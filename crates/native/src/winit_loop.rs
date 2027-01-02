//! The loop of winit for an app that draws in one window of its own and
//! asks for it itself: the way a program ran before it started as an
//! application on a platform ([`crate::winit_platform`]).
//!
//! The app says what it needs as [`Hosted`], in neutral words. This module
//! is the only one that answers winit for it: [`run`] runs the loop,
//! [`Handler`] is the handler for a loop the program made itself, and
//! [`WinitLoop`] gives the app the calls of winit's handler, for a program
//! whose own handler passes them on.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use mikui_core::platform::window_event::WindowEvent;
use mikui_core::platform::HostWindow;
use winit::application::ApplicationHandler;
use winit::event;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

use crate::winit_window::{attributes, WindowRequest, WinitWindow};

/// Why the loop has to end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// The window was closed, or the app has nothing more to show.
    Close,
    /// The window, its renderer or a frame failed; the text says how.
    Failed(String),
}

/// An app that draws in one window, which the loop opens for it.
pub trait Hosted {
    /// The window the app wants.
    fn window_request(&self) -> WindowRequest;

    /// The app may draw. It calls `open` for its window unless it has one.
    fn start(
        &mut self,
        open: &mut dyn FnMut() -> Result<Rc<dyn HostWindow>, String>,
    ) -> Option<End>;

    /// The app may not draw until the next [`start`](Self::start).
    fn pause(&mut self);

    /// The window the app took, while it has one.
    fn window(&self) -> Option<Rc<dyn HostWindow>>;

    /// An event of the app's window.
    fn event(&mut self, event: WindowEvent) -> Option<End>;

    /// The loop is about to sleep. The answer is when to wake it at the
    /// latest; `None` lets it sleep until the next event.
    fn tick(&mut self) -> Option<Instant>;
}

fn end_loop(event_loop: &ActiveEventLoop, end: Option<End>) {
    match end {
        None => return,
        Some(End::Close) => {}
        Some(End::Failed(error)) => eprintln!("mikui-graphics: {error}"),
    }
    event_loop.exit();
}

fn is_window_of<T: Hosted + ?Sized>(app: &T, id: WindowId) -> bool {
    app.window().is_some_and(|window| {
        window
            .as_any()
            .downcast_ref::<WinitWindow>()
            .is_some_and(|window| window.window().id() == id)
    })
}

/// The calls of winit's handler on an app, for a program whose own handler
/// passes them on. Every [`Hosted`] app has them.
pub trait WinitLoop: Hosted {
    /// winit's `resumed`: opens the window the app asks for.
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let request = self.window_request();
        let end = self.start(&mut || {
            let window = event_loop
                .create_window(attributes(&request))
                .map_err(|error| error.to_string())?;
            let window: Rc<dyn HostWindow> = Rc::new(WinitWindow::new(Arc::new(window)));
            Ok(window)
        });
        end_loop(event_loop, end);
    }

    /// winit's `suspended`.
    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.pause();
    }

    /// winit's `window_event`. An event of another window is left alone.
    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: event::WindowEvent,
    ) {
        if !is_window_of(self, window_id) {
            return;
        }
        let end = self.event(crate::winit_events::window_event(&event));
        end_loop(event_loop, end);
    }

    /// winit's `about_to_wait`: sleeps until the app's next deadline, or
    /// until an event when it has none.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(match self.tick() {
            Some(deadline) => ControlFlow::WaitUntil(deadline),
            None => ControlFlow::Wait,
        });
    }
}

impl<T: Hosted + ?Sized> WinitLoop for T {}

/// winit's handler for `app`, for a loop the program made itself:
/// `event_loop.run_app(&mut Handler(&mut app))`.
pub struct Handler<'a, T: Hosted + ?Sized>(pub &'a mut T);

impl<T: Hosted + ?Sized> ApplicationHandler for Handler<'_, T> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        WinitLoop::resumed(self.0, event_loop);
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        WinitLoop::suspended(self.0, event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: event::WindowEvent,
    ) {
        WinitLoop::window_event(self.0, event_loop, window_id, event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        WinitLoop::about_to_wait(self.0, event_loop);
    }
}

/// Why [`run`] did not run to the end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError {
    /// The loop could not be made.
    Start(String),
    /// The loop ended with an error.
    Run(String),
}

/// Runs `app` on a loop of winit until it ends.
pub fn run<T: Hosted + ?Sized>(app: &mut T) -> Result<(), RunError> {
    let event_loop = EventLoop::new().map_err(|error| RunError::Start(error.to_string()))?;
    event_loop
        .run_app(&mut Handler(app))
        .map_err(|error| RunError::Run(error.to_string()))
}
