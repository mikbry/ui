//! Convenience prelude for scene UI authors.
//!
//! Matches the shape of `mikui::prelude::*` in [`miklabs/ui`]: one glob import
//! brings in the builder, the theme variants, and the geometry types a
//! scene-based panel typically needs, so call sites stay terse:
//!
//! ```
//! use mikui_wgpu::prelude::*;
//! # let theme = WgpuTheme::default();
//! # let mut scene = Scene::new(Size::new(320.0, 200.0));
//! # let mut layout: PanelLayout<()> = PanelLayout::default();
//! # let content = Rect::new(Point::new(10.0, 10.0), Size::new(300.0, 180.0));
//! let mut ui = UiBuilder::<()>::new(&mut scene, &mut layout, &theme, content);
//! ui.heading("Inspector").subheading("Terrain patch");
//! ```
//!
//! Keep individual paths (e.g. `components::titled_panel`) for one-off
//! escape hatches where the builder does not cover a shape yet.
//!
//! [`miklabs/ui`]: https://github.com/mikbry/ui

#[cfg(any(feature = "winit", target_arch = "wasm32"))]
pub use crate::app::WgpuApp;
pub use crate::builder::{ListRow, NumberRow, UiBuilder};
pub use crate::components;
#[cfg(any(feature = "winit", target_arch = "wasm32"))]
pub use crate::high_level::Mikui;
pub use crate::renderer::WgpuRenderer;
pub use crate::theme::{
    BadgeSize, BadgeVariant, ButtonSize, ButtonState, ButtonVariant, DotSize, DotVariant,
    PanelStyle, TextVariant, ToastVariant, WgpuTheme,
};
pub use crate::types::{
    Axis, Color, DotAnimation, HitRegion, PanelLayout, Point, Rect, Scene, Size, TextStyle,
};
