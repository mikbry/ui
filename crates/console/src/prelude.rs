//! Convenience prelude for console-backed apps.
//!
//! Mirrors the shape of `mikui_web::prelude` and `mikui_graphics::prelude`:
//! one glob import brings in the cross-platform component tree from
//! [`mikui_core::prelude`] plus the console-side [`Mikui`] entry point.

pub use crate::app::ConsoleApp;
pub use crate::calendar::{CalendarFocus, ConsoleCalendar};
pub use crate::carousel::{CarouselFocus, CarouselKeyOutcome, CarouselLine, ConsoleCarousel};
pub use crate::components::{ConsoleButton, Line};
pub use crate::high_level::Mikui;
pub use crate::renderer::ConsoleRenderer;
pub use crate::sidebar::{ConsoleSidebar, SidebarArea, SidebarFocus, SidebarItem};
pub use crate::{ConsoleResizable, ConsoleToastStack};
pub use mikui_core::prelude::*;
