// Only the Windows console input mode bindings allow unsafe code locally.
#![cfg_attr(not(windows), forbid(unsafe_code))]
#![cfg_attr(windows, deny(unsafe_code))]
//! # mikui-console — terminal/TUI backend for mikui
//!
//! `mikui-console` is one of the *backend crates* of the mikui workspace. It
//! consumes the shared component contract defined in [`mikui_core`] and
//! turns it into terminal output via `crossterm`.
//!
//! ## Module layout (aligned with [`mikui_web`] / [`mikui_graphics`])
//!
//! Every backend exposes the same five-module shape so the bridge crate
//! ([`mikui`]) can dispatch against a uniform surface and follow-up backends
//! have a template to copy:
//!
//! - [`app`] — backend app object ([`app::ConsoleApp`]); long-lived
//!   state (terminal size, selection cursor) that survives between frames.
//! - [`renderer`] — output surface ([`renderer::ConsoleRenderer`]); the
//!   only place that talks to `crossterm` / `stdout`.
//! - [`components`] — backend-specific projections of the
//!   [`mikui_core::components`] tree ([`components::ConsoleButton`],
//!   [`components::Line`], and the [`components::walk_tree`] walker).
//! - [`high_level`] — the [`Mikui`] entry point that composes the three
//!   above; this is what the bridge crate ([`mikui`]) re-exports.
//! - [`prelude`] — one-glob import for end users.
//!
//! ## What does *not* belong here
//!
//! Cross-platform component types, headless logic, theme primitives, layout
//! contracts, and input event shapes live in [`mikui_core`]. The console
//! backend depends on the contract crate — it never redefines those types.
//!
//! [`mikui`]: https://docs.rs/mikui
//! [`mikui_web`]: https://docs.rs/mikui-web
//! [`mikui_graphics`]: https://docs.rs/mikui-graphics

pub mod app;
pub mod calendar;
pub mod carousel;
pub mod components;
pub mod drawer_console;
pub mod high_level;
mod measure;
pub mod navigation_menu;
// Shared overlay contract (#271) key mapping + sync glue — not one of the
// five modules above; see this module's own doc for why.
pub mod overlay;
pub mod prelude;
pub mod renderer;
pub mod sheet;
pub mod sidebar;
pub mod terminal_text;
pub mod toast;

pub use app::ConsoleApp;
pub use calendar::{CalendarFocus, ConsoleCalendar};
pub use carousel::{CarouselFocus, CarouselKeyOutcome, CarouselLine, ConsoleCarousel};
pub use components::resizable::ConsoleResizable;
pub use components::{ConsoleButton, Line};
pub use high_level::Mikui;
pub use navigation_menu::ConsoleNavigationMenu;
pub use renderer::ConsoleRenderer;
pub use sidebar::{ConsoleSidebar, SidebarArea, SidebarFocus, SidebarItem};
pub use toast::ConsoleToastStack;

// Bounded generic modal owner; independent of the legacy Sheet/alert paths.
pub mod generic_dialog;

// Mirrors `prelude::*` at the crate root (#565) so `use mikui_console::*;`
// and `use mikui_console::prelude::*;` resolve to the same set of names.
// `Mikui` above (explicit) shadows `mikui_core::prelude`'s own `Mikui`
// component type, the same way `prelude` shadows it with its own explicit
// `pub use crate::high_level::Mikui;`.
pub use mikui_core::prelude::*;
