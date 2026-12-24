//! The CSS colour behind the canvas while the browser mixes a scrim.
//!
//! A browser mixes a translucent element with what is under it in the colour
//! space of the display, which a page cannot read. A canvas that mixes a
//! scrim's colour into its own pixels therefore differs from the same overlay
//! in the DOM on a display whose transfer curve is not sRGB's. While a scrim
//! is painted the canvas instead lowers its alpha
//! ([`mikui_graphics::EmbeddedRenderer::set_scrims_in_alpha`]) and its element
//! gets the scrim's colour as background.

use mikui_graphics::{Primitive, Scene};
use web_sys::CssStyleDeclaration;

/// The inline declarations a background can be set with. The shorthand comes
/// first: with `var()` in it, its longhands read as empty.
const BACKGROUND: [&str; 10] = [
    "background",
    "background-color",
    "background-image",
    "background-position-x",
    "background-position-y",
    "background-size",
    "background-repeat",
    "background-attachment",
    "background-origin",
    "background-clip",
];

/// The one colour of the scrims of `scene`. `None` without a scrim, or when
/// they differ: an element has one background colour.
pub(super) fn shared_color(scene: &Scene) -> Option<[f32; 3]> {
    let mut colors = scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Scrim(scrim) => Some([scrim.color.r, scrim.color.g, scrim.color.b]),
            _ => None,
        });
    let first = colors.next()?;
    colors.all(|color| color == first).then_some(first)
}

/// The canvas is opaque except while the browser mixes a scrim.
pub(super) fn alpha_mode(through: Option<[f32; 3]>) -> wgpu::CompositeAlphaMode {
    match through {
        Some(_) => wgpu::CompositeAlphaMode::PreMultiplied,
        None => wgpu::CompositeAlphaMode::Auto,
    }
}

pub(super) struct ScrimBackdrop {
    color: [f32; 3],
    /// The element's own inline declarations: name, value and priority.
    own: Vec<(&'static str, String, String)>,
}

impl ScrimBackdrop {
    /// Lay `color` behind the canvas, or put the element's own inline
    /// background back.
    pub(super) fn show(
        current: &mut Option<Self>,
        style: &CssStyleDeclaration,
        color: Option<[f32; 3]>,
    ) {
        if current.as_ref().map(|shown| shown.color) == color {
            return;
        }
        let shown = current.take();
        let Some(color) = color else {
            if let Some(shown) = shown {
                let _ = style.remove_property("background");
                restore(style, &shown.own);
            }
            return;
        };
        let own = shown.map_or_else(|| read(style), |shown| shown.own);
        let [r, g, b] = color.map(|c| (c * 255.0).round() as u8);
        // The shorthand also removes an image, and `content-box` keeps the
        // colour out of any padding.
        let _ = style.set_property_with_priority(
            "background",
            &format!("content-box rgb({r}, {g}, {b})"),
            "important",
        );
        *current = Some(Self { color, own });
    }
}

fn read(style: &CssStyleDeclaration) -> Vec<(&'static str, String, String)> {
    BACKGROUND
        .into_iter()
        .filter_map(|name| {
            let value = style.get_property_value(name).unwrap_or_default();
            (!value.is_empty()).then(|| (name, value, style.get_property_priority(name)))
        })
        .collect()
}

fn restore(style: &CssStyleDeclaration, own: &[(&'static str, String, String)]) {
    for (name, value, priority) in own {
        let _ = style.set_property_with_priority(name, value, priority);
        // The shorthand stands for every longhand after it.
        if *name == "background" {
            break;
        }
    }
}
