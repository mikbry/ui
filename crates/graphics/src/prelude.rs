//! Convenience prelude for scene UI authors.
//!
//! Matches the shape of `mikui::prelude::*` in [`miklabs/ui`]: one glob import
//! brings in the components module, the theme variants, and the geometry
//! types a scene-based panel typically needs, so call sites stay terse:
//!
//! ```
//! use mikui_graphics::prelude::*;
//! let theme = WgpuTheme::default();
//! let mut scene = Scene::new(Size::new(320.0, 200.0));
//! let title = Rect::new(Point::new(10.0, 10.0), Size::new(300.0, 24.0));
//! components::heading(&mut scene, title, "Inspector", &theme);
//! ```
//!
//! [`miklabs/ui`]: https://github.com/mikbry/ui

#[cfg(any(native_shell, target_arch = "wasm32"))]
pub use crate::app::WgpuApp;
pub use crate::components;
#[cfg(any(native_shell, target_arch = "wasm32"))]
pub use crate::high_level::Mikui;
pub use crate::renderer::WgpuRenderer;
pub use crate::theme::{
    BadgeSize, BadgeVariant, ButtonSize, ButtonState, ButtonVariant, DotSize, DotVariant,
    PanelStyle, TextVariant, ToastVariant, WgpuTheme,
};
pub use crate::types::{
    Axis, Color, DotAnimation, HitRegion, PanelLayout, Point, Rect, Scene, Size, TextStyle,
};
