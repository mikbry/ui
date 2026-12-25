//! Application state and async work (ADR 0026).
//!
//! A [`State`] is a value with one owner: the application, a window or a
//! component. A [`Scope`] names an owner and creates its states and tasks. A
//! task runs a future on the interface thread and stops with its owner. Another
//! thread sends changes through a [`Remote`], and off the web a task awaits work
//! on a thread with `spawn_blocking`. A [`Resource`] is data that loads by
//! itself, for a view or the application. The [`Engine`] underneath knows no type of
//! the application's values.
//!
//! ```
//! use std::cell::Cell;
//! use std::rc::Rc;
//!
//! use mikui_core::application::{Application, Window};
//! use mikui_core::platform::{PlatformEvent, TestPlatform};
//!
//! let app = Application::new().window(Window::new());
//! let count = app.state(0);
//! app.spawn(async move { count.update(|count| *count += 1) });
//!
//! let seen = Rc::new(Cell::new(0));
//! let shown = Rc::clone(&seen);
//! app.run_on(&mut TestPlatform::new(), move |context| {
//!     if *context.event == PlatformEvent::Wake {
//!         shown.set(count.get());
//!     }
//! })
//! .unwrap();
//! assert_eq!(seen.get(), 1);
//! ```

#[cfg(not(target_arch = "wasm32"))]
mod blocking;
pub(crate) mod engine;
mod handle;
pub(crate) use handle::expect;
mod remote;
pub(crate) mod resource;
mod task;

#[cfg(not(target_arch = "wasm32"))]
pub use blocking::{spawn_blocking, Blocking, BlockingError, Stop};
pub use engine::Engine;
pub use handle::{Panicked, Scope, State, StateError, StateId};
pub use remote::{Limits, Remote};
pub use resource::{Resource, ResourceError};
pub use task::{Task, TaskError};

/// Marker trait for component state
pub trait ComponentState: Clone + Send + Sync + 'static {}
