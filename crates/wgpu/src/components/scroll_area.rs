//! `scroll_area` — ties a caller-owned [`ScrollState`](crate::scroll::ScrollState)'s
//! offset/extent to the existing [`scrollbar`](super::scrollbar) draw
//! function (#194, C9 of #173).
//!
//! Like [`super::slider::slider`], this computes the track/thumb geometry
//! itself from the state and the caller-supplied viewport rect, draws
//! through the existing [`scrollbar`](super::scrollbar) primitive (left
//! untouched — its signature and the one rendering contract it has, "caller
//! precomputes both rects", stay exactly as #194 found them), and hands back
//! a [`ScrollAreaRegions`] so the caller can hit-test wheel/drag input
//! against the same rects that were drawn.
//!
//! This function only draws the vertical scrollbar chrome; it does not clip
//! or draw the scrolled content itself — that's the caller's layout/content
//! concern (whatever components are being scrolled), same division of
//! responsibility `text_field_editable` has with the text it's given.

use crate::scroll::ScrollState;
use crate::theme::ScrollbarStyle;
use crate::types::{Insets, Point, Rect, Scene, Size};

use super::scrollbar;

/// The border-inset content viewport for a `ScrollArea`'s outer (border)
/// box, plus that viewport's own corner radius — concentric with the
/// outer box's, reduced by the border width. #513 review round 8: this is
/// the *one* computation every consumer of "the ScrollArea's real content
/// space" must read, never separately re-derive from the outer rect,
/// corner radius, and border width at its own call site — rounds 3-7 each
/// independently re-derived this (the content clip, the divider
/// corner-clearance, the scrollbar track margin, the focus-ring radius)
/// and drifted from each other release after release; this round's bug
/// (child layout and scroll limits still reading the *outer* rect while
/// the clip reads the inset one) is the same pattern recurring yet again
/// at a new call site. One computation, used everywhere, can't drift from
/// itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollAreaViewport {
    pub rect: Rect,
    pub corner_radius: f32,
}

impl ScrollAreaViewport {
    /// `outer_corner_radius` is the outer (border) box's own, un-reduced
    /// corner radius; pass `0.0` when only `rect`'s position/size matters
    /// and `corner_radius`'s value is never read (e.g. a pure scroll-limit
    /// calculation).
    pub fn new(outer_rect: Rect, outer_corner_radius: f32, border_width: f32) -> Self {
        Self {
            rect: outer_rect.inset(Insets::all(border_width)),
            corner_radius: (outer_corner_radius - border_width).max(0.0),
        }
    }
}

/// Hit-testable regions returned by [`scroll_area`], modeled on
/// [`super::slider::SliderRegions`]. `track_rect` additionally serves as the
/// wheel-hit region some callers may want the whole `viewport_rect` for
/// instead (wheel scrolling conventionally fires anywhere over the content,
/// not just over the thin scrollbar strip).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollAreaRegions {
    pub viewport_rect: Rect,
    pub track_rect: Rect,
    pub thumb_rect: Rect,
}

/// Pure track/thumb geometry for a scroll area occupying `viewport_rect`,
/// with no drawing side effect — [`scroll_area`] calls this, then draws.
/// A host that needs to hit-test the exact rects [`scroll_area`] last
/// painted (#335: `mikui-wgpu`'s `WgpuApp` drag/keyboard-paging input,
/// routed against a `ScrollArea`'s thumb) recomputes them through this
/// function instead, with no `Scene` to draw into.
///
/// `corner_radius` (#513 review follow-up) is the enclosing container's own
/// rounded-corner radius, if any (`0.0` for a square one) — the track is
/// vertically inset by this much on both ends so the thumb's own (smaller)
/// pill rounding never pokes past a rounded container's larger rounding at
/// either scroll extreme. This is the *only* place that margin is computed:
/// every caller, drawing or hit-testing, must go through this one function
/// with the same `corner_radius` so neither ever drifts from the other —
/// an earlier version computed the margined viewport separately at each
/// paint call site, which left `WgpuApp`'s drag hit-testing (still calling
/// this function with the bare, un-inset `viewport_rect`) disagreeing with
/// where the thumb actually drew, making part of a visually-valid thumb
/// unclickable.
pub fn scroll_area_regions(
    viewport_rect: Rect,
    track_width: f32,
    corner_radius: f32,
    state: &ScrollState,
    min_thumb_len: f32,
) -> ScrollAreaRegions {
    // #513 review round 8: subtracting the *full* `corner_radius` from
    // both ends can collapse (or, clamped by `Rect::inset`, zero out) the
    // track on a short viewport / large-radius combination, eliminating
    // the scrollbar — and drag — entirely even though content genuinely
    // overflows. Cap the margin so at least `min_thumb_len` of track
    // height always survives whenever the viewport itself is at least
    // that tall; below that, the margin shrinks toward `0.0` rather than
    // the track going negative, same trade-off `ScrollState::thumb_len`'s
    // own `min_len` cap already makes (round 5): a thumb/track smaller
    // than the usual minimum beats a scrollbar that can't exist at all.
    let margin = corner_radius
        .max(0.0)
        .min(((viewport_rect.size.height - min_thumb_len).max(0.0) * 0.5).max(0.0));
    let margined_viewport = viewport_rect.inset(Insets::symmetric(0.0, margin));
    let track_rect = Rect::new(
        Point::new(
            margined_viewport.width_end() - track_width,
            margined_viewport.origin.y,
        ),
        Size::new(track_width, margined_viewport.size.height),
    );
    let thumb_len = state.thumb_len(track_rect.size.height, min_thumb_len);
    let thumb_pos = state.thumb_pos(track_rect.size.height, thumb_len);
    let thumb_rect = Rect::new(
        Point::new(track_rect.origin.x, track_rect.origin.y + thumb_pos),
        Size::new(track_width, thumb_len),
    );

    ScrollAreaRegions {
        viewport_rect,
        track_rect,
        thumb_rect,
    }
}

/// Draw the scrollbar for a scroll area occupying `viewport_rect`, with the
/// track as a `track_width`-wide strip along the viewport's right edge.
/// `state` supplies the current offset/extent (read-only here — the caller
/// drives it from wheel/drag/keyboard/gamepad input, then calls this once
/// per frame to draw). `corner_radius` — see [`scroll_area_regions`]'s own
/// doc comment.
pub fn scroll_area(
    scene: &mut Scene,
    viewport_rect: Rect,
    track_width: f32,
    corner_radius: f32,
    state: &ScrollState,
    style: &ScrollbarStyle,
) -> ScrollAreaRegions {
    let regions = scroll_area_regions(
        viewport_rect,
        track_width,
        corner_radius,
        state,
        style.min_thumb_len,
    );
    scrollbar(scene, regions.track_rect, regions.thumb_rect, style);
    regions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::WgpuTheme;
    use crate::types::{Primitive, Size as TypesSize};

    fn viewport() -> Rect {
        Rect::new(Point::new(0.0, 0.0), Size::new(300.0, 400.0))
    }

    #[test]
    fn scroll_area_emits_track_and_thumb_quads() {
        let mut scene = Scene::new(TypesSize::new(300.0, 400.0));
        let theme = WgpuTheme::default();
        let state = ScrollState::new(1200.0, 400.0);
        scroll_area(&mut scene, viewport(), 8.0, 0.0, &state, &theme.scrollbar());

        let quads = scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(_)))
            .count();
        assert_eq!(quads, 2);
    }

    #[test]
    fn scroll_area_track_sits_at_the_viewport_right_edge() {
        let mut scene = Scene::new(TypesSize::new(300.0, 400.0));
        let theme = WgpuTheme::default();
        let state = ScrollState::new(1200.0, 400.0);
        let regions = scroll_area(&mut scene, viewport(), 8.0, 0.0, &state, &theme.scrollbar());

        assert_eq!(regions.track_rect.origin.x, 300.0 - 8.0);
        assert_eq!(regions.track_rect.size.width, 8.0);
        assert_eq!(regions.track_rect.size.height, 400.0);
    }

    #[test]
    fn scroll_area_thumb_grows_to_cover_most_of_the_track_when_content_nearly_fits() {
        let mut scene = Scene::new(TypesSize::new(300.0, 400.0));
        let theme = WgpuTheme::default();
        // Content barely exceeds the viewport: thumb should be most of the
        // track, not clamped down to the minimum.
        let state = ScrollState::new(420.0, 400.0);
        let regions = scroll_area(&mut scene, viewport(), 8.0, 0.0, &state, &theme.scrollbar());

        assert!(regions.thumb_rect.size.height > regions.track_rect.size.height * 0.9);
    }

    #[test]
    fn scroll_area_thumb_moves_down_as_offset_increases() {
        let mut scene = Scene::new(TypesSize::new(300.0, 400.0));
        let theme = WgpuTheme::default();

        let mut state = ScrollState::new(1200.0, 400.0);
        let regions_top = scroll_area(&mut scene, viewport(), 8.0, 0.0, &state, &theme.scrollbar());
        assert_eq!(regions_top.thumb_rect.origin.y, 0.0);

        state.scroll_to_end();
        let mut scene2 = Scene::new(TypesSize::new(300.0, 400.0));
        let regions_bottom = scroll_area(
            &mut scene2,
            viewport(),
            8.0,
            0.0,
            &state,
            &theme.scrollbar(),
        );
        assert_eq!(
            regions_bottom.thumb_rect.origin.y,
            regions_bottom.track_rect.height_end() - regions_bottom.thumb_rect.size.height
        );
    }

    #[test]
    fn scroll_area_on_unscrollable_content_fills_the_entire_track() {
        let mut scene = Scene::new(TypesSize::new(300.0, 400.0));
        let theme = WgpuTheme::default();
        let state = ScrollState::new(100.0, 400.0); // content fits entirely
        let regions = scroll_area(&mut scene, viewport(), 8.0, 0.0, &state, &theme.scrollbar());

        assert_eq!(
            regions.thumb_rect.size.height,
            regions.track_rect.size.height
        );
        assert_eq!(regions.thumb_rect.origin.y, regions.track_rect.origin.y);
    }

    /// #513 review follow-up: a nonzero `corner_radius` must vertically
    /// inset the track by that much on both ends — the single source of
    /// truth every caller (drawing and hit-testing alike) shares, so a
    /// margined paint can never drift from an un-margined hit-test the
    /// way two separately computed rects did (review round 4).
    #[test]
    fn nonzero_corner_radius_insets_the_track_vertically_on_both_ends() {
        let mut scene = Scene::new(TypesSize::new(300.0, 400.0));
        let theme = WgpuTheme::default();
        let state = ScrollState::new(1200.0, 400.0);
        let regions = scroll_area(&mut scene, viewport(), 8.0, 8.0, &state, &theme.scrollbar());

        assert_eq!(regions.track_rect.origin.y, 8.0);
        assert_eq!(regions.track_rect.size.height, 400.0 - 16.0);
    }

    /// #513 review round 8: a short viewport combined with a corner
    /// radius that's large relative to it used to subtract the *full*
    /// radius from both ends unconditionally — on a 12px-tall viewport
    /// with an 8px radius that's `12 - 16 = -4`, clamped by `Rect::inset`
    /// to a `0`-height track, eliminating the scrollbar (and drag)
    /// entirely even though content genuinely overflows it.
    #[test]
    fn short_viewport_with_a_large_corner_radius_still_leaves_a_positive_track_and_travel() {
        let mut scene = Scene::new(TypesSize::new(300.0, 12.0));
        let theme = WgpuTheme::default();
        let short_viewport = Rect::new(Point::new(0.0, 0.0), Size::new(300.0, 12.0));
        let state = ScrollState::new(500.0, 12.0);
        let regions = scroll_area(
            &mut scene,
            short_viewport,
            8.0,
            8.0,
            &state,
            &theme.scrollbar(),
        );

        assert!(
            regions.track_rect.size.height > 0.0,
            "the track must never collapse to zero height: {:?}",
            regions.track_rect
        );
        assert!(
            regions.thumb_rect.size.height < regions.track_rect.size.height - 0.5,
            "the thumb must leave genuine drag travel on a short, \
             large-radius viewport: thumb {:?}, track {:?}",
            regions.thumb_rect,
            regions.track_rect
        );
    }
}
