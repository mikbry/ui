//! Convenience prelude for web-backed apps.
//!
//! Mirrors the shape of `mikui_console::prelude` and `mikui_graphics::prelude`:
//! one glob import brings in the cross-platform component tree from
//! [`mikui_core::prelude`] plus the web-side [`Mikui`] entry point and
//! component wrappers.

pub use crate::app::{FontMode, WebApp};
pub use crate::components::{WebButton, WebToggle};
pub use crate::high_level::Mikui;
pub use crate::live_update::{DomKeyedChildren, DomMount, DomReorderLevel, DomUpdateError};
pub use crate::platform::WebPlatformHost;
pub use crate::render::{CustomWebRenderable, WebRendererRegistry};
pub use crate::renderer::WebRenderer;
pub use crate::utils::*;
pub use mikui_core::prelude::*;
