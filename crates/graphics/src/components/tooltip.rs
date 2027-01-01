//! Tooltip bubble atom (#192).
//!
//! A tooltip appears on hover **or** keyboard/gamepad focus of its
//! anchor — never hover-only. The hover/focus state machine lives in
//! [`crate::tooltip::TooltipState`] (a caller-owned, per-frame state like
//! [`crate::pointer::PointerState`] — see that module for why); this
//! module only positions and paints the bubble once the caller has
//! decided, via [`crate::tooltip::TooltipState::is_visible`], that it
//! should be shown.
//!
//! Sizing follows the same caller-measures contract as
//! [`crate::components::badge`]: the caller supplies `content_size` — no
//! glyph-measurement API is exposed at this layer yet (tracked by
//! #182/#233 for an exact-width case). [`tooltip_rect`] turns that size
//! plus the anchor's rect into a placed bubble rect: it flips to the
//! opposite side when the preferred placement would run off the anchor's
//! edge of the viewport, then clamps into the viewport bounds as a last
//! resort (e.g. an anchor near a corner with no room on either side).
//!
//! As of #271, that flip/clamp placement math itself lives in
//! [`mikui_core::overlay::place_anchored`] — the shared anchored-placement
//! primitive underneath every overlay-style surface, not just tooltips.
//! [`tooltip_rect`] is now a thin wrapper that converts to/from
//! `mikui-graphics`'s own geometry at the call site (same pattern
//! `mikui-layout::geometry` already documents) and keeps its pre-#271
//! signature — `TooltipPlacement`, `tooltip_rect`, `TOOLTIP_GAP_PX` are all
//! still public API other call sites (`bridge.rs`,
//! `examples/host-embed-wgpu`) depend on.
//!
//! Paint order is z-order in this immediate-mode [`Scene`]: call [`tooltip`]
//! **last** in the frame so the bubble always draws over everything else.
//! [`tooltip`] pushes no [`crate::walker::HitTestEntry`] — the bubble is
//! display-only and must never itself be hoverable (a hoverable tooltip
//! could never close once the real cursor left the anchor).
//!
//! With `slug`, supported bubble chrome uses the shared rounded fill/inset
//! border path; text stays in its existing lane. Without `slug`, or for
//! unsupported geometry, the original Quad is retained. Tooltip has no shadow.

use mikui_core::overlay::{self, Anchor};

use crate::scene::{Quad, Scene, Stroke, Text};
use crate::theme::WgpuTheme;
use crate::types::{CornerRadii, Point, Rect, Size, TextStyle};

#[cfg(test)]
#[path = "tooltip_chrome_tests.rs"]
mod chrome_tests;

/// Which side of the anchor the bubble prefers to render on. [`tooltip_rect`]
/// flips to the opposite side when the preferred side would run off the
/// viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TooltipPlacement {
    Top,
    Bottom,
    Left,
    Right,
}

impl From<TooltipPlacement> for overlay::Side {
    fn from(placement: TooltipPlacement) -> Self {
        match placement {
            TooltipPlacement::Top => overlay::Side::Top,
            TooltipPlacement::Bottom => overlay::Side::Bottom,
            TooltipPlacement::Left => overlay::Side::Left,
            TooltipPlacement::Right => overlay::Side::Right,
        }
    }
}

fn to_core_point(point: Point) -> mikui_core::geometry::Point {
    mikui_core::geometry::Point::new(point.x, point.y)
}

fn to_core_size(size: Size) -> mikui_core::geometry::Size {
    mikui_core::geometry::Size::new(size.width, size.height)
}

fn to_core_rect(rect: Rect) -> mikui_core::geometry::Rect {
    mikui_core::geometry::Rect::new(to_core_point(rect.origin), to_core_size(rect.size))
}

fn from_core_rect(rect: mikui_core::geometry::Rect) -> Rect {
    Rect::new(
        Point::new(rect.origin.x, rect.origin.y),
        Size::new(rect.size.width, rect.size.height),
    )
}

/// Default gap, in pixels, between the anchor's edge and the bubble.
pub const TOOLTIP_GAP_PX: f32 = 6.0;

/// Compute the tooltip bubble's rect for `content_size`, placed against
/// `anchor` on the given `placement` side and offset by `gap` pixels,
/// flipping to the opposite side first if the preferred side would run off
/// `viewport`, then clamping the result so the bubble never draws outside
/// `viewport`.
///
/// Pure geometry — no theme, no scene — so callers (and tests) can reuse it
/// without constructing a [`WgpuTheme`]. Delegates to
/// [`mikui_core::overlay::place_anchored`] (#271).
pub fn tooltip_rect(
    anchor: Rect,
    content_size: Size,
    placement: TooltipPlacement,
    gap: f32,
    viewport: Size,
) -> Rect {
    from_core_rect(overlay::place_anchored(
        Anchor::Element(to_core_rect(anchor)),
        to_core_size(content_size),
        placement.into(),
        gap,
        to_core_size(viewport),
    ))
}

/// Emit a tooltip bubble into `scene` at `rect` with `content` text.
///
/// The caller decides visibility ([`crate::tooltip::TooltipState::is_visible`])
/// and position ([`tooltip_rect`]) — this function only paints. Call it
/// last in the frame (see the module docs on paint order).
pub fn tooltip(scene: &mut Scene, rect: Rect, content: impl Into<String>, theme: &WgpuTheme) {
    let style = theme.tooltip_style();

    let chrome = Quad {
        rect,
        fill: style.fill,
        corner_radii: CornerRadii::all(style.corner_radius),
        stroke: Some(Stroke {
            color: style.stroke,
            width: style.stroke_width,
        }),
    };
    // Keep the original quad for geometry the rounded path cannot represent.
    // This guard is local to Tooltip; other components keep their own policy.
    #[cfg(feature = "slug")]
    let supported = rect.origin.x.is_finite()
        && rect.origin.y.is_finite()
        && rect.size.width.is_finite()
        && rect.size.height.is_finite()
        && rect.size.width > 0.0
        && rect.size.height > 0.0
        && style.corner_radius.is_finite()
        && style.stroke_width.is_finite();
    #[cfg(not(feature = "slug"))]
    let supported = true;
    if supported {
        super::rounded_chrome::emit_rounded_chrome(scene, chrome);
    } else {
        scene.quad(chrome);
    }

    let label_style = TextStyle {
        color: style.label_color,
        ..style.label_style
    };
    let label_height = label_style.line_height_px;
    let label_rect = Rect::new(
        Point::new(
            rect.origin.x + style.padding.left,
            rect.origin.y + (rect.size.height - label_height) * 0.5,
        ),
        Size::new(
            (rect.size.width - style.padding.left - style.padding.right).max(0.0),
            label_height,
        ),
    );
    scene.text(Text {
        rect: label_rect,
        content: content.into(),
        style: label_style,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Primitive;

    fn scene() -> Scene {
        Scene::new(Size::new(400.0, 300.0))
    }

    #[test]
    fn emits_chrome_then_text_without_a_shadow() {
        let theme = WgpuTheme::default();
        let mut s = scene();
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(80.0, 24.0));
        tooltip(&mut s, rect, "Save", &theme);

        assert_eq!(s.primitives.len(), 2);
        #[cfg(not(feature = "slug"))]
        assert!(matches!(s.primitives[0], Primitive::Quad(_)));
        #[cfg(feature = "slug")]
        assert!(matches!(
            s.primitives[0],
            Primitive::VectorPathWithBorder { .. }
        ));
        assert!(matches!(s.primitives[1], Primitive::Text(_)));
    }

    #[test]
    fn text_content_is_preserved() {
        let theme = WgpuTheme::default();
        let mut s = scene();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(80.0, 24.0));
        tooltip(&mut s, rect, "Undo", &theme);
        let text = s
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) => Some(t),
                _ => None,
            })
            .expect("a text primitive");
        assert_eq!(text.content, "Undo");
    }

    #[test]
    fn top_placement_sits_above_and_centered_on_anchor() {
        let anchor = Rect::new(Point::new(100.0, 100.0), Size::new(40.0, 20.0));
        let content = Size::new(60.0, 24.0);
        let viewport = Size::new(400.0, 300.0);
        let rect = tooltip_rect(anchor, content, TooltipPlacement::Top, 6.0, viewport);
        assert_eq!(rect.origin.y, 100.0 - 6.0 - 24.0);
        assert_eq!(rect.origin.x, 100.0 + (40.0 - 60.0) * 0.5);
    }

    #[test]
    fn flips_to_bottom_when_top_would_run_off_viewport() {
        let anchor = Rect::new(Point::new(100.0, 2.0), Size::new(40.0, 20.0));
        let content = Size::new(60.0, 24.0);
        let viewport = Size::new(400.0, 300.0);
        let rect = tooltip_rect(anchor, content, TooltipPlacement::Top, 6.0, viewport);
        assert_eq!(
            rect.origin.y,
            2.0 + 20.0 + 6.0,
            "must flip below the anchor"
        );
    }

    #[test]
    fn flips_to_right_when_left_would_run_off_viewport() {
        let anchor = Rect::new(Point::new(2.0, 100.0), Size::new(20.0, 20.0));
        let content = Size::new(60.0, 24.0);
        let viewport = Size::new(400.0, 300.0);
        let rect = tooltip_rect(anchor, content, TooltipPlacement::Left, 6.0, viewport);
        assert_eq!(
            rect.origin.x,
            2.0 + 20.0 + 6.0,
            "must flip to the right of the anchor"
        );
    }

    #[test]
    fn clamps_into_viewport_when_even_the_flipped_side_does_not_fit() {
        // The viewport is too short for the bubble on either side of the
        // anchor — the bubble must still stay on-screen (pinned to the
        // top) rather than running off the flipped side too.
        let anchor = Rect::new(Point::new(10.0, 0.0), Size::new(40.0, 10.0));
        let content = Size::new(60.0, 500.0);
        let viewport = Size::new(400.0, 300.0);
        let rect = tooltip_rect(anchor, content, TooltipPlacement::Top, 6.0, viewport);
        assert_eq!(rect.origin.y, 0.0);
    }

    #[test]
    fn clamps_horizontally_when_centered_bubble_would_overhang_the_edge() {
        // Anchor near the left edge; a wide, centered bubble would start
        // at a negative x — must clamp to 0 instead of running off-screen.
        let anchor = Rect::new(Point::new(5.0, 100.0), Size::new(20.0, 20.0));
        let content = Size::new(100.0, 24.0);
        let viewport = Size::new(400.0, 300.0);
        let rect = tooltip_rect(anchor, content, TooltipPlacement::Top, 6.0, viewport);
        assert!(rect.origin.x >= 0.0);
    }
}
