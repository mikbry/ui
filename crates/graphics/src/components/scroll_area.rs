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

use mikui_runtime::view_geometry::Frameless;
use mikui_runtime::{AppTree, Direction, NodeId};

use crate::scene::Scene;
use crate::scroll::ScrollState;
use crate::theme::ScrollbarStyle;
use crate::types::{Insets, Point, Rect, Size};
use crate::walker::SCROLLBAR_TRACK_WIDTH_PX;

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

std::thread_local! {
    static PAINTED: std::cell::RefCell<Vec<(bool, ScrollAreaRegions)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}
const PAINTED_KEPT: usize = 256;

/// Test/debug: runs `paint` and returns the scroll area bars it drew during it,
/// or since the last [`forget_painted_scroll_areas`] in it, in the coordinates
/// it was given, before any transform around them.
#[doc(hidden)]
pub fn painted_scroll_areas(paint: impl FnOnce()) -> Vec<ScrollAreaRegions> {
    painted_scroll_bars(paint)
        .into_iter()
        .map(|(_, regions)| regions)
        .collect()
}

/// [`painted_scroll_areas`], saying of each bar whether it is horizontal.
#[doc(hidden)]
pub fn painted_scroll_bars(paint: impl FnOnce()) -> Vec<(bool, ScrollAreaRegions)> {
    PAINTED.with_borrow_mut(Vec::clear);
    paint();
    PAINTED.with_borrow_mut(std::mem::take)
}

/// Test/debug: a new walk starts, and what an earlier one drew is discarded.
#[doc(hidden)]
pub fn forget_painted_scroll_areas() {
    PAINTED.with_borrow_mut(Vec::clear);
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
/// painted (#335: `mikui-graphics`'s `WgpuApp` drag/keyboard-paging input,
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
    // #539: the thumb/track are pill-shaped (`scrollbar`'s own
    // `CornerRadii::all(width * 0.5)`), so the corner this margin protects
    // against is itself already rounded by `track_width * 0.5` before the
    // container's larger `corner_radius` ever gets a chance to cut into
    // it. Margining by the *full* `corner_radius` (#513 round 4's
    // original fix) ignored that and gave away `track_width * 0.5` of
    // track height at each end for nothing — exactly the gap this issue
    // found: shadcn has no such margin at all (it insets its reference
    // scrollbar by a flat 1px padding, not a radius-derived one), so the
    // extra, unneeded margin here left the webgpu thumb visibly shorter
    // and starting lower than shadcn's for the same scroll fraction.
    //
    // `corner_radius - track_width * 0.5` is not just a smaller margin,
    // it's the *exact* minimal one: with the thumb's corner circle
    // (radius `r = track_width * 0.5`) centered `margin + r` from the
    // viewport's top/bottom and `r` from its right edge, and the
    // container's own corner circle (radius `R = corner_radius`)
    // centered `R` from both edges, `margin = R - r` puts the distance
    // between the two centers at exactly `R - r`. Every point on the
    // thumb's corner circle is then at most `(R - r) + r = R` from the
    // container's corner center — inside the container's circle
    // everywhere, tangent to it at exactly one point. Any smaller margin
    // pushes part of the thumb's corner outside that circle (reproducing
    // #513 round 4's original bug); any larger margin is wasted track
    // height the thumb didn't need to give up.
    // `.max(0.0)` once `track_width * 0.5 >= corner_radius` (the pill's
    // own rounding already exceeds the container's — nothing to protect
    // against) and the existing `min_thumb_len`-derived cap below (#513
    // round 8) both still apply unchanged: this only tightens how large a
    // margin *would* be requested before that cap or floor kick in.
    //
    // #539 review follow-up: `track_width * 0.5` is only the thumb's
    // *rendered* corner radius when the thumb is at least as tall as
    // `track_width` — `tessellate_quad`'s own `max_r = min(width,
    // height) * 0.5` clamp (the same clamp `rect_contains_rounded` uses
    // for hit-testing) shrinks it further for a thumb *shorter* than
    // `track_width`, which `min_thumb_len` can legitimately ask for (a
    // caller is free to set `min_thumb_len < track_width`). Assuming the
    // larger, unclamped `track_width * 0.5` radius there understates how
    // rounded the corner the margin must clear actually is, so the thumb
    // can poke back past the container's corner — the very bug this
    // margin exists to prevent, just reached through a short thumb
    // instead of a non-pill one.
    //
    // There's no closed-form `thumb_len` to clamp the radius against yet
    // here, since the real one (below) is computed *from* `track_rect`,
    // which this margin itself still has to produce — using it directly
    // would be circular. Two bounds break the cycle without iterating:
    // `margin` can never exceed `corner_radius` or `margin_cap` (below)
    // regardless of what radius assumption produced it (both are plain
    // upper bounds on the `.min`/`.max` chain below, true for any input),
    // so the smallest `track_rect.size.height` this call could possibly
    // produce — pessimistic, but always at least as small as the real
    // one — is `viewport_rect`'s height less twice that worst-case
    // margin. `ScrollState::thumb_len` is non-decreasing in its
    // `track_len` argument, so running that same pessimistic height
    // through it yields a `thumb_len` that's likewise never larger than
    // the real, final one — safe to clamp the radius against.
    //
    // #536 finding 1: `margin_cap` used to be the same `min_thumb_len`-
    // derived term in both uses below regardless of viewport height — it
    // protects a full, un-shrunk `min_thumb_len` thumb from ever having
    // to compete with the margin for space. But a viewport shorter than
    // `min_thumb_len` can never draw that thumb size anyway
    // (`ScrollState::thumb_len` floors it at `min(min_thumb_len,
    // track_len * 0.75)`, never the untouched `min_thumb_len` itself once
    // `track_len < min_thumb_len`), so that cap forced `margin` to `0` —
    // giving away *all* corner clearance to protect a thumb size that
    // was never going to exist (reproduced: a `w-80 h-6` `ScrollArea`'s
    // 22px viewport against a 24px `min_thumb_len` zeroed the margin
    // outright, letting the compact thumb cover (315.5, 1.5), inside the
    // container's own 8px-radius border band).
    //
    // The fix shrinks the thumb instead, but only where a straight
    // (non-curved) band actually exists to shrink *into* — a viewport at
    // most `2 * corner_radius` tall is curved corner-to-corner with no
    // straight run at all (#513 round 8's own short-viewport/large-radius
    // regression test: 12px tall against an 8px radius), so no margin,
    // however small the thumb, could produce genuine clearance there;
    // keeping round 8's original cap in that regime sacrifices the
    // (unreachable) clearance for drag travel instead, exactly as before.
    // Once the viewport *is* taller than `2 * corner_radius`, the only
    // real constraint left is geometric (`margin` can't exceed half the
    // viewport, or the track would go negative) — not `min_thumb_len`,
    // which the thumb-shrinking path below already handles on its own.
    let margin_cap = if viewport_rect.size.height > corner_radius.max(0.0) * 2.0 {
        corner_radius
            .max(0.0)
            .min((viewport_rect.size.height * 0.5).max(0.0))
    } else {
        corner_radius
            .max(0.0)
            .min(((viewport_rect.size.height - min_thumb_len).max(0.0) * 0.5).max(0.0))
    };
    let margin_upper_bound = margin_cap;
    let track_len_lower_bound = (viewport_rect.size.height - margin_upper_bound * 2.0).max(0.0);
    let thumb_len_lower_bound = state.thumb_len(track_len_lower_bound, min_thumb_len);
    let pill_radius_lower_bound = track_width.min(thumb_len_lower_bound) * 0.5;
    let margin = (corner_radius - pill_radius_lower_bound)
        .max(0.0)
        .min(margin_cap);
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

const REFERENCE_TRACK_PX: f32 = 10.0;
const REFERENCE_THUMB_PX: f32 = 7.0;
const REFERENCE_MIN_THUMB_PX: f32 = 16.0;
/// From the track's outer edge, and from both its ends, to the thumb.
const REFERENCE_GAP_PX: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarAxis {
    Vertical,
    Horizontal,
}

/// The reference's track and thumb: flush with the viewport's edge, without
/// a margin for its corners. `offset` counts from the inline start. With
/// `both` bars, only the horizontal track gives up the corner.
pub(crate) fn reference_bar_regions(
    viewport_rect: Rect,
    axis: BarAxis,
    rtl: bool,
    both: bool,
    content_len: f32,
    offset: f32,
) -> ScrollAreaRegions {
    let Rect { origin, size } = viewport_rect;
    let (view_len, cross) = match axis {
        BarAxis::Vertical => (size.height.max(0.0), size.width),
        BarAxis::Horizontal => (size.width.max(0.0), size.height),
    };
    let thickness = cross.clamp(0.0, REFERENCE_TRACK_PX);
    let track_rect = match axis {
        BarAxis::Vertical => {
            let x = if rtl {
                origin.x
            } else {
                viewport_rect.width_end() - thickness
            };
            Rect::new(Point::new(x, origin.y), Size::new(thickness, view_len))
        }
        BarAxis::Horizontal => {
            let corner = if both { REFERENCE_TRACK_PX } else { 0.0 };
            let len = (view_len - corner).max(0.0);
            let x = if rtl {
                origin.x + view_len - len
            } else {
                origin.x
            };
            let y = viewport_rect.height_end() - thickness;
            Rect::new(Point::new(x, y), Size::new(len, thickness))
        }
    };
    let track_len = match axis {
        BarAxis::Vertical => track_rect.size.height,
        BarAxis::Horizontal => track_rect.size.width,
    };

    let rail = (track_len - 2.0 * REFERENCE_GAP_PX).max(0.0);
    let content_len = content_len.max(view_len);
    let shown = track_len.min(view_len - 2.0 * REFERENCE_GAP_PX).max(0.0);
    let thumb_len = if content_len > 0.0 {
        (shown * view_len / content_len)
            .max(REFERENCE_MIN_THUMB_PX)
            .min(rail)
    } else {
        rail
    };
    let max_offset = content_len - view_len;
    let fraction = if max_offset > 0.0 {
        (offset / max_offset).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let place = REFERENCE_GAP_PX.min(track_len * 0.5) + (rail - thumb_len) * fraction;

    let outer = REFERENCE_GAP_PX.min(thickness);
    let thumb = REFERENCE_THUMB_PX.min(thickness - outer);
    let thumb_rect = match axis {
        BarAxis::Vertical => {
            let x = if rtl {
                track_rect.origin.x + outer
            } else {
                track_rect.width_end() - outer - thumb
            };
            let y = track_rect.origin.y + place;
            Rect::new(Point::new(x, y), Size::new(thumb, thumb_len))
        }
        BarAxis::Horizontal => {
            let x = if rtl {
                track_rect.width_end() - place - thumb_len
            } else {
                track_rect.origin.x + place
            };
            let y = track_rect.height_end() - outer - thumb;
            Rect::new(Point::new(x, y), Size::new(thumb_len, thumb))
        }
    };

    ScrollAreaRegions {
        viewport_rect,
        track_rect,
        thumb_rect,
    }
}

/// Which bar an area has. Paint and hit tests both ask here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AreaBar {
    /// A built-in panel's: [`scroll_area_regions`].
    Frameless,
    /// [`reference_bar_regions`].
    Reference { rtl: bool },
}

/// A bar, with the span its thumb moves in along its axis.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LaidBar {
    pub regions: ScrollAreaRegions,
    pub rail_start: f32,
    pub rail_len: f32,
}

impl AreaBar {
    pub fn of(tree: &AppTree, area: NodeId) -> Self {
        if tree.presentation::<Frameless>(area).is_some() {
            Self::Frameless
        } else {
            Self::Reference {
                rtl: tree.direction(area) == Direction::Rtl,
            }
        }
    }

    /// The horizontal bar; a built-in panel has none. With `both`, the
    /// vertical bar is there too.
    pub fn lay_across(
        self,
        viewport: ScrollAreaViewport,
        state: &ScrollState,
        both: bool,
    ) -> Option<LaidBar> {
        match self {
            Self::Frameless => None,
            Self::Reference { rtl } => {
                let regions = reference_bar_regions(
                    viewport.rect,
                    BarAxis::Horizontal,
                    rtl,
                    both,
                    state.content_len(),
                    state.offset(),
                );
                Some(LaidBar {
                    regions,
                    rail_start: regions.track_rect.origin.x + REFERENCE_GAP_PX,
                    rail_len: (regions.track_rect.size.width - 2.0 * REFERENCE_GAP_PX).max(0.0),
                })
            }
        }
    }

    /// The vertical bar.
    pub fn lay(
        self,
        viewport: ScrollAreaViewport,
        state: &ScrollState,
        min_thumb_len: f32,
    ) -> LaidBar {
        match self {
            Self::Frameless => {
                let regions = scroll_area_regions(
                    viewport.rect,
                    SCROLLBAR_TRACK_WIDTH_PX,
                    viewport.corner_radius,
                    state,
                    min_thumb_len,
                );
                LaidBar {
                    regions,
                    rail_start: regions.track_rect.origin.y,
                    rail_len: regions.track_rect.size.height,
                }
            }
            Self::Reference { rtl } => {
                let regions = reference_bar_regions(
                    viewport.rect,
                    BarAxis::Vertical,
                    rtl,
                    false,
                    state.content_len(),
                    state.offset(),
                );
                LaidBar {
                    regions,
                    rail_start: regions.track_rect.origin.y + REFERENCE_GAP_PX,
                    rail_len: (regions.track_rect.size.height - 2.0 * REFERENCE_GAP_PX).max(0.0),
                }
            }
        }
    }
}

/// Draws a bar and notes it for [`painted_scroll_areas`].
pub(crate) fn paint_bar(
    scene: &mut Scene,
    axis: BarAxis,
    regions: ScrollAreaRegions,
    style: &ScrollbarStyle,
) {
    scrollbar(scene, regions.track_rect, regions.thumb_rect, style);
    PAINTED.with_borrow_mut(|painted| {
        if painted.len() < PAINTED_KEPT {
            painted.push((axis == BarAxis::Horizontal, regions));
        }
    });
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
    paint_bar(scene, BarAxis::Vertical, regions, style);
    regions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Primitive;
    use crate::theme::WgpuTheme;
    use crate::types::Size as TypesSize;

    fn viewport() -> Rect {
        Rect::new(Point::new(0.0, 0.0), Size::new(300.0, 400.0))
    }

    #[test]
    fn scroll_area_delegates_visible_and_transparent_chrome_to_scrollbar() {
        use crate::types::Color;

        let mut state = ScrollState::new(1200.0, 400.0);
        state.scroll_to(300.0);
        for visible in [false, true] {
            let mut scene = Scene::new(TypesSize::new(300.0, 400.0));
            let mut delegated = Scene::new(scene.viewport);
            let mut style = WgpuTheme::default().scrollbar();
            if visible {
                style.track_fill = Color::rgb(0.5, 0.25, 0.0);
            }
            let regions = scroll_area(&mut scene, viewport(), 8.0, 12.0, &state, &style);
            assert_eq!(regions.viewport_rect, viewport());
            assert!(regions.track_rect.origin.y > viewport().origin.y);
            assert!(regions.thumb_rect.origin.y > regions.track_rect.origin.y);
            assert!(regions.thumb_rect.height_end() < regions.track_rect.height_end());
            scrollbar(
                &mut delegated,
                regions.track_rect,
                regions.thumb_rect,
                &style,
            );
            assert_eq!(scene.primitives, delegated.primitives);

            #[cfg(feature = "slug")]
            {
                assert_eq!(
                    matches!(scene.primitives[0], Primitive::VectorPath(_)),
                    visible
                );
                assert!(matches!(scene.primitives[1], Primitive::VectorPath(_)));
            }
            #[cfg(not(feature = "slug"))]
            assert!(scene
                .primitives
                .iter()
                .all(|p| matches!(p, Primitive::Quad(_))));
        }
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
    /// inset the track on both ends — the single source of truth every
    /// caller (drawing and hit-testing alike) shares, so a margined paint
    /// can never drift from an un-margined hit-test the way two separately
    /// computed rects did (review round 4). #539: the margin itself is
    /// `corner_radius - track_width * 0.5` (the minimal amount that keeps
    /// the pill thumb's own, smaller corner circle inside the container's
    /// larger one — see `scroll_area_regions`'s doc comment), not the
    /// *full* `corner_radius` #513 used — track_width 8.0 here contributes
    /// back 4.0 of the 8.0px radius this test used to subtract outright.
    #[test]
    fn nonzero_corner_radius_insets_the_track_by_radius_minus_half_track_width() {
        let mut scene = Scene::new(TypesSize::new(300.0, 400.0));
        let theme = WgpuTheme::default();
        let state = ScrollState::new(1200.0, 400.0);
        let regions = scroll_area(&mut scene, viewport(), 8.0, 8.0, &state, &theme.scrollbar());

        assert_eq!(
            regions.track_rect.origin.y, 4.0,
            "8.0 radius - 8.0/2 track width"
        );
        assert_eq!(regions.track_rect.size.height, 400.0 - 8.0);
    }

    /// #539: once the pill thumb's own corner radius (`track_width * 0.5`)
    /// already matches or exceeds the container's `corner_radius`, the
    /// thumb's corner circle is already tangent-or-inside the container's
    /// without any margin at all — `scroll_area_regions` must not request
    /// a negative margin (which `Rect::inset` would otherwise treat as an
    /// *outset*, growing the track past the viewport).
    #[test]
    fn corner_radius_no_larger_than_half_track_width_needs_no_margin() {
        let mut scene = Scene::new(TypesSize::new(300.0, 400.0));
        let theme = WgpuTheme::default();
        let state = ScrollState::new(1200.0, 400.0);
        // track_width 8.0 -> pill radius 4.0, which already covers this
        // 3.0px container radius.
        let regions = scroll_area(&mut scene, viewport(), 8.0, 3.0, &state, &theme.scrollbar());

        assert_eq!(regions.track_rect.origin.y, 0.0);
        assert_eq!(regions.track_rect.size.height, 400.0);
    }

    /// #539 review follow-up: a thumb shorter than `track_width` renders
    /// with a smaller corner radius than `track_width * 0.5` —
    /// `tessellate_quad`'s own `max_r = min(width, height) * 0.5` clamp
    /// (see `scroll_area_regions`'s doc comment) shrinks it further.
    /// Assuming the larger, unclamped radius there understates how much
    /// margin the thumb's corner actually needs and lets it poke past
    /// the container's rounded corner — reproduced here with a
    /// `min_thumb_len` smaller than `track_width`, checked at both
    /// scroll extremes the same way
    /// `scrollbar_thumb_stays_clear_of_the_rounded_container_corners_at_both_scroll_extremes`
    /// (`walker.rs`) checks the ordinary (taller-than-`track_width`)
    /// thumb case.
    #[test]
    fn short_thumb_narrower_than_track_stays_clear_of_rounded_corners_at_both_extremes() {
        fn assert_corner_circle_contained(
            thumb_corner_center: Point,
            container_corner_center: Point,
            container_radius: f32,
            thumb_radius: f32,
            label: &str,
        ) {
            let dist = ((thumb_corner_center.x - container_corner_center.x).powi(2)
                + (thumb_corner_center.y - container_corner_center.y).powi(2))
            .sqrt();
            assert!(
                dist + thumb_radius <= container_radius + 0.01,
                "{label}: thumb corner circle (center {thumb_corner_center:?}, \
                 radius {thumb_radius}) must stay fully inside the container's \
                 rounded corner (center {container_corner_center:?}, radius \
                 {container_radius}): dist {dist} + thumb_radius {thumb_radius} \
                 = {}",
                dist + thumb_radius
            );
        }

        let track_width = 8.0;
        let corner_radius = 8.0;
        // Shorter than `track_width` -> the rendered pill corner clamps to
        // half of *this*, not half of `track_width`.
        let min_thumb_len = 4.0;
        let viewport_rect = viewport();

        let mut state = ScrollState::new(100_000.0, viewport_rect.size.height);
        let regions_top = scroll_area_regions(
            viewport_rect,
            track_width,
            corner_radius,
            &state,
            min_thumb_len,
        );
        let thumb_radius_top = track_width.min(regions_top.thumb_rect.size.height) * 0.5;
        let top_right_corner_center = Point::new(
            viewport_rect.width_end() - corner_radius,
            viewport_rect.origin.y + corner_radius,
        );
        let thumb_top_corner_center = Point::new(
            regions_top.thumb_rect.width_end() - thumb_radius_top,
            regions_top.thumb_rect.origin.y + thumb_radius_top,
        );
        assert_corner_circle_contained(
            thumb_top_corner_center,
            top_right_corner_center,
            corner_radius,
            thumb_radius_top,
            "top scroll extreme",
        );

        state.scroll_to_end();
        let regions_bottom = scroll_area_regions(
            viewport_rect,
            track_width,
            corner_radius,
            &state,
            min_thumb_len,
        );
        let thumb_radius_bottom = track_width.min(regions_bottom.thumb_rect.size.height) * 0.5;
        let bottom_right_corner_center = Point::new(
            viewport_rect.width_end() - corner_radius,
            viewport_rect.height_end() - corner_radius,
        );
        let thumb_bottom_corner_center = Point::new(
            regions_bottom.thumb_rect.width_end() - thumb_radius_bottom,
            regions_bottom.thumb_rect.height_end() - thumb_radius_bottom,
        );
        assert_corner_circle_contained(
            thumb_bottom_corner_center,
            bottom_right_corner_center,
            corner_radius,
            thumb_radius_bottom,
            "bottom scroll extreme",
        );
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

    /// Ground-truth corner-clearance check shared by the #536 regression
    /// tests below: samples points all the way around the thumb's own
    /// rendered rounded corner (not just its center-to-center distance —
    /// a margin that overshoots the *exact* minimal value moves the
    /// thumb's corner center past the container's own corner center,
    /// which `assert_corner_circle_contained` above would wrongly flag
    /// even though every point on that corner is still provably inside;
    /// `rect_contains_rounded` is the same point-in-rounded-rect test the
    /// real renderer's hit-testing uses) and checks each is actually
    /// inside the container's rounded box via [`crate::types::
    /// rect_contains_rounded`] — the same test real hit-testing and
    /// painting correctness rest on, not a simplified circle-in-circle
    /// approximation that only holds when the margin happens to be
    /// *exactly* the minimal value.
    fn assert_thumb_corner_clears_container(
        viewport_rect: Rect,
        corner_radius: f32,
        thumb_rect: Rect,
        thumb_radius: f32,
        at_top: bool,
        label: &str,
    ) {
        use crate::types::{rect_contains_rounded, CornerRadii};
        let corner_center = if at_top {
            Point::new(
                thumb_rect.width_end() - thumb_radius,
                thumb_rect.origin.y + thumb_radius,
            )
        } else {
            Point::new(
                thumb_rect.width_end() - thumb_radius,
                thumb_rect.height_end() - thumb_radius,
            )
        };
        let samples = 400;
        for i in 0..samples {
            let theta = i as f32 / samples as f32 * std::f32::consts::TAU;
            let point = Point::new(
                corner_center.x + thumb_radius * theta.cos(),
                corner_center.y + thumb_radius * theta.sin(),
            );
            assert!(
                rect_contains_rounded(viewport_rect, CornerRadii::all(corner_radius), point),
                "{label}: the thumb's own rounded corner pokes outside the \
                 container's rounded corner at sampled point {point:?} \
                 (corner circle center {corner_center:?}, thumb radius \
                 {thumb_radius}, container radius {corner_radius}, \
                 viewport {viewport_rect:?})"
            );
        }
    }

    /// #536 finding 1: a `w-80 h-6` `ScrollArea`'s 22px content viewport
    /// (24px minus the 1px hairline border on each side) is shorter than
    /// this crate's own 24px `min_thumb_len` default — the bug this round
    /// found zeroed the corner-clearance margin outright whenever that
    /// happened, regardless of `corner_radius`, even though 22px
    /// comfortably clears `2 * corner_radius` (14px here) and so has a
    /// genuine straight band to clear into. The fix shrinks the thumb
    /// below `min_thumb_len` instead, preserving corner clearance and
    /// leaving real drag travel.
    #[test]
    fn compact_viewport_shorter_than_min_thumb_len_still_clears_rounded_corners() {
        let track_width = 8.0;
        let corner_radius = 7.0;
        let min_thumb_len = 24.0;
        let viewport_rect = Rect::new(Point::new(0.0, 0.0), Size::new(320.0, 22.0));

        let mut state = ScrollState::new(100_000.0, viewport_rect.size.height);
        let regions_top = scroll_area_regions(
            viewport_rect,
            track_width,
            corner_radius,
            &state,
            min_thumb_len,
        );
        assert!(
            regions_top.thumb_rect.size.height < regions_top.track_rect.size.height - 0.01,
            "the compact thumb must still leave genuine drag travel: thumb {:?}, track {:?}",
            regions_top.thumb_rect,
            regions_top.track_rect
        );
        let thumb_radius_top = track_width.min(regions_top.thumb_rect.size.height) * 0.5;
        assert_thumb_corner_clears_container(
            viewport_rect,
            corner_radius,
            regions_top.thumb_rect,
            thumb_radius_top,
            true,
            "top scroll extreme",
        );

        state.scroll_to_end();
        let regions_bottom = scroll_area_regions(
            viewport_rect,
            track_width,
            corner_radius,
            &state,
            min_thumb_len,
        );
        let thumb_radius_bottom = track_width.min(regions_bottom.thumb_rect.size.height) * 0.5;
        assert_thumb_corner_clears_container(
            viewport_rect,
            corner_radius,
            regions_bottom.thumb_rect,
            thumb_radius_bottom,
            false,
            "bottom scroll extreme",
        );
    }

    /// #536 finding 1 regression sweep: every viewport height in the
    /// feasible band (`> 2 * corner_radius`, where a genuine straight
    /// segment exists to clear into) must get real corner clearance *and*
    /// leave real drag travel — not just the single 22px height finding 1
    /// originally reported.
    #[test]
    fn every_viewport_height_above_twice_the_corner_radius_clears_corners_with_travel() {
        let track_width = 8.0;
        let corner_radius = 7.0;
        let min_thumb_len = 24.0;

        // 2 * corner_radius = 14.0 — every height here is strictly above
        // that feasibility threshold.
        for height_px in [15, 16, 18, 20, 22, 30, 45, 60] {
            let height = height_px as f32;
            let viewport_rect = Rect::new(Point::new(0.0, 0.0), Size::new(320.0, height));
            let mut state = ScrollState::new(100_000.0, height);

            let regions_top = scroll_area_regions(
                viewport_rect,
                track_width,
                corner_radius,
                &state,
                min_thumb_len,
            );
            assert!(
                regions_top.track_rect.size.height > 0.0,
                "height {height}: track must never collapse to zero"
            );
            assert!(
                regions_top.thumb_rect.size.height < regions_top.track_rect.size.height - 0.01,
                "height {height}: thumb must leave genuine drag travel: thumb {:?}, track {:?}",
                regions_top.thumb_rect,
                regions_top.track_rect
            );
            let thumb_radius_top = track_width.min(regions_top.thumb_rect.size.height) * 0.5;
            assert_thumb_corner_clears_container(
                viewport_rect,
                corner_radius,
                regions_top.thumb_rect,
                thumb_radius_top,
                true,
                &format!("height {height}, top scroll extreme"),
            );

            state.scroll_to_end();
            let regions_bottom = scroll_area_regions(
                viewport_rect,
                track_width,
                corner_radius,
                &state,
                min_thumb_len,
            );
            let thumb_radius_bottom = track_width.min(regions_bottom.thumb_rect.size.height) * 0.5;
            assert_thumb_corner_clears_container(
                viewport_rect,
                corner_radius,
                regions_bottom.thumb_rect,
                thumb_radius_bottom,
                false,
                &format!("height {height}, bottom scroll extreme"),
            );
        }
    }

    /// The border-inset viewport of an area of the reference's examples.
    fn inside(width: f32, height: f32) -> Rect {
        Rect::new(
            Point::new(1.0, 1.0),
            TypesSize::new(width - 2.0, height - 2.0),
        )
    }

    fn assert_rect(found: Rect, [x, y, width, height]: [f32; 4], case: &str) {
        let found = [
            found.origin.x,
            found.origin.y,
            found.size.width,
            found.size.height,
        ];
        for (found_value, value) in found.iter().zip([x, y, width, height]) {
            assert!(
                (found_value - value).abs() < 0.07,
                "{case}: {found:?} is not {:?}",
                [x, y, width, height]
            );
        }
    }

    // The numbers of the reference's `demo`, `rtl` and `horizontal-demo`.
    #[test]
    fn the_reference_bar_of_one_axis_has_the_measured_places() {
        for rtl in [false, true] {
            let (track_x, thumb_x) = if rtl { (1.0, 2.0) } else { (181.0, 183.0) };
            for (offset, y) in [(0.0, 2.0), (100.0, 16.9), (813.0, 122.75), (1626.0, 243.5)] {
                let bar = reference_bar_regions(
                    inside(192.0, 288.0),
                    BarAxis::Vertical,
                    rtl,
                    false,
                    286.0 + 1626.0,
                    offset,
                );
                assert_rect(bar.track_rect, [track_x, 1.0, 10.0, 286.0], "track");
                assert_rect(bar.thumb_rect, [thumb_x, y, 7.0, 42.5], "thumb");
            }
        }
        for (offset, x) in [(0.0, 2.0), (100.0, 41.4), (291.0, 116.7), (582.0, 231.4)] {
            let bar = reference_bar_regions(
                inside(384.0, 458.0),
                BarAxis::Horizontal,
                false,
                false,
                382.0 + 582.0,
                offset,
            );
            assert_rect(bar.track_rect, [1.0, 447.0, 382.0, 10.0], "track");
            assert_rect(bar.thumb_rect, [x, 449.0, 150.6, 7.0], "thumb");
        }
    }

    // 192x288 with a content of 500x600.
    #[test]
    fn with_both_bars_only_the_horizontal_track_gives_up_the_corner() {
        for rtl in [false, true] {
            let (track_x, thumb_x) = if rtl { (1.0, 2.0) } else { (181.0, 183.0) };
            for (offset, y) in [(0.0, 2.0), (157.0, 76.3), (314.0, 150.6)] {
                let bar = reference_bar_regions(
                    inside(192.0, 288.0),
                    BarAxis::Vertical,
                    rtl,
                    true,
                    600.0,
                    offset,
                );
                assert_rect(bar.track_rect, [track_x, 1.0, 10.0, 286.0], "track");
                assert_rect(bar.thumb_rect, [thumb_x, y, 7.0, 135.4], "thumb");
            }
            let (track_x, places) = if rtl {
                (11.0, [121.6, 66.8, 12.0])
            } else {
                (1.0, [2.0, 56.8, 111.6])
            };
            for (offset, x) in [0.0, 155.0, 310.0].into_iter().zip(places) {
                let bar = reference_bar_regions(
                    inside(192.0, 288.0),
                    BarAxis::Horizontal,
                    rtl,
                    true,
                    500.0,
                    offset,
                );
                assert_rect(bar.track_rect, [track_x, 277.0, 180.0, 10.0], "track");
                assert_rect(bar.thumb_rect, [x, 279.0, 68.4, 7.0], "thumb");
            }
        }
    }

    #[test]
    fn a_very_long_content_leaves_the_reference_thumb_16px() {
        for (offset, y) in [(0.0, 2.0), (9857.0, 136.0), (19714.0, 270.0)] {
            let bar = reference_bar_regions(
                inside(192.0, 288.0),
                BarAxis::Vertical,
                false,
                false,
                20000.0,
                offset,
            );
            assert_rect(bar.thumb_rect, [183.0, y, 7.0, 16.0], "thumb");
        }
    }

    #[test]
    fn a_very_short_reference_track_keeps_its_thumb_inside() {
        for length in [0.0, 0.5, 1.0, 2.0, 3.0, 9.0, 12.0, 18.0, 30.0] {
            for axis in [BarAxis::Vertical, BarAxis::Horizontal] {
                for (rtl, both) in [(false, false), (false, true), (true, false), (true, true)] {
                    for offset in [0.0, 50.0, 1000.0] {
                        let size = match axis {
                            BarAxis::Vertical => TypesSize::new(100.0, length),
                            BarAxis::Horizontal => TypesSize::new(length, 100.0),
                        };
                        let viewport = Rect::new(Point::new(5.0, 7.0), size);
                        let bar = reference_bar_regions(viewport, axis, rtl, both, 1000.0, offset);
                        let (track, thumb) = (bar.track_rect, bar.thumb_rect);
                        let case = format!("{length} {axis:?} {rtl} {both} {offset}");
                        for rect in [track, thumb] {
                            assert!(rect.size.width >= 0.0 && rect.size.height >= 0.0, "{case}");
                        }
                        assert!(thumb.origin.x >= track.origin.x - 0.001, "{case}: {bar:?}");
                        assert!(thumb.origin.y >= track.origin.y - 0.001, "{case}: {bar:?}");
                        assert!(
                            thumb.width_end() <= track.width_end() + 0.001,
                            "{case}: {bar:?}"
                        );
                        assert!(
                            thumb.height_end() <= track.height_end() + 0.001,
                            "{case}: {bar:?}"
                        );
                    }
                }
            }
        }
    }

    /// The reference keeps no margin for the corners. Its thumb stays inside
    /// the 8px corner of the border box; at the 7px curve inside the border it
    /// passes by less than 0.05px, as the reference's does.
    #[test]
    fn the_reference_thumb_stays_inside_the_rounded_border_box_at_both_ends() {
        let area = Rect::new(Point::new(0.0, 0.0), TypesSize::new(192.0, 288.0));
        for rtl in [false, true] {
            for (offset, at_top) in [(0.0, true), (1626.0, false)] {
                let bar = reference_bar_regions(
                    inside(192.0, 288.0),
                    BarAxis::Vertical,
                    rtl,
                    false,
                    1912.0,
                    offset,
                );
                let thumb = bar.thumb_rect;
                let radius = thumb.size.width * 0.5;
                let x = thumb.origin.x + radius;
                let y = if at_top {
                    thumb.origin.y + radius
                } else {
                    thumb.height_end() - radius
                };
                let corner_x = if rtl { 8.0 } else { area.width_end() - 8.0 };
                let corner_y = if at_top { 8.0 } else { area.height_end() - 8.0 };
                let reach = (x - corner_x).hypot(y - corner_y) + radius;
                assert!(reach <= 8.0, "outside the border box: {reach}");
                assert!(reach - 7.0 < 0.05, "past the inner curve: {}", reach - 7.0);
            }
        }
    }
}
