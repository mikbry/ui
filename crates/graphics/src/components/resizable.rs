//! Retained scene and input state for the headless two-panel split.

use mikui_core::headless::{Resizable, ResizableOrientation};

use super::button::{emit_focus_ring, halo_color};
use crate::{rect_contains, Color, CornerRadii, Point, Quad, Rect, Scene, Size, WgpuTheme};

#[cfg(native_shell)]
pub(crate) mod retained;

const DIVIDER_EXTENT: f32 = 24.0;

/// Panel layout and visible hit regions, all in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResizableRegions {
    /// Full layout bounds, in primary/secondary order even in RTL.
    pub panels: [Rect; 2],
    /// Visible panel bounds. Intersect descendant hits with these clips.
    pub panel_clips: [Option<Rect>; 2],
    pub divider: Rect,
    pub divider_hit: Option<Rect>,
}

#[derive(Clone, Copy, PartialEq)]
struct Placement {
    bounds: Rect,
    clip: Option<Rect>,
    span: f32,
}

struct Drag<P> {
    pointer: P,
    origin: f64,
    primary: f64,
    span: f64,
}

/// A split for hosts that compose their own scenes, focus order and hit tests.
///
/// Pass the effective ancestor clip (including the viewport) to [Self::set_bounds]
/// and use logical coordinates throughout. Route primary presses in paint
/// order. Once a press is accepted, keep routing that pointer's moves and
/// release before descendant or host input, including outside the split.
/// The host is responsible for platform capture where needed and must forward
/// cancellation when capture is lost.
pub struct WgpuResizable<P> {
    model: Resizable,
    reversed: bool,
    placement: Option<Placement>,
    focused: bool,
    drag: Option<Drag<P>>,
}

impl<P: Eq> WgpuResizable<P> {
    /// Reverse horizontal placement and input for a right-to-left split.
    /// Vertical splits always start at the top.
    pub fn new(model: Resizable, reversed: bool) -> Self {
        Self {
            reversed: reversed && model.orientation() == ResizableOrientation::Horizontal,
            model,
            placement: None,
            focused: false,
            drag: None,
        }
    }

    pub fn model(&self) -> &Resizable {
        &self.model
    }

    /// Refresh layout before paint or input when host bounds change. Invalid,
    /// fully clipped, or divider-only layouts have no paint or new presses.
    /// Changing the split bounds cancels an uncommitted drag. Clip changes
    /// only affect visibility.
    pub fn set_bounds(&mut self, bounds: Rect, clip: Rect) {
        let span = self.extent(bounds.size) - DIVIDER_EXTENT;
        let placement = (span > 0.0 && valid_rect(bounds)).then(|| Placement {
            bounds,
            clip: valid_rect(clip)
                .then(|| bounds.intersect(clip))
                .filter(|clip| valid_rect(*clip)),
            span,
        });
        if self.placement == placement {
            return;
        }
        if self.placement.map(|p| p.bounds) != placement.map(|p| p.bounds) {
            self.cancel_drag();
        }
        self.placement = placement;
        self.focused &= self.divider_visible();
    }

    /// Clear geometry, focus and capture on hide or removal. Committed sizes
    /// survive if the host later lays out this same instance.
    pub fn unmount(&mut self) {
        self.cancel_drag();
        self.placement = None;
        self.focused = false;
    }

    pub fn regions(&self) -> Option<ResizableRegions> {
        let placement = self.placement?;
        let clip = placement.clip?;
        let (panels, divider) = self.split_rects(placement);
        let visible = |rect: Rect| {
            let clipped = rect.intersect(clip);
            valid_rect(clipped).then_some(clipped)
        };
        Some(ResizableRegions {
            panels,
            panel_clips: panels.map(visible),
            divider,
            divider_hit: visible(divider),
        })
    }

    #[cfg(native_shell)]
    pub(crate) fn divider_rect(&self) -> Option<Rect> {
        self.placement
            .map(|placement| self.split_rects(placement).1)
    }

    fn split_rects(&self, Placement { bounds, span, .. }: Placement) -> ([Rect; 2], Rect) {
        let primary = (f64::from(span) * self.model.sizes()[0] / 100.0) as f32;
        let (leading, trailing) = if self.reversed {
            (span - primary, primary)
        } else {
            (primary, span - primary)
        };
        let first = self.slice(bounds, 0.0, leading);
        let divider = self.slice(bounds, leading, DIVIDER_EXTENT);
        let last = self.slice(bounds, leading + DIVIDER_EXTENT, trailing);
        let panels = if self.reversed {
            [last, first]
        } else {
            [first, last]
        };
        (panels, divider)
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused && self.divider_visible();
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Route an unmodified key press or repeat from the host's focus order.
    /// A recognized key is consumed even when already at a size limit.
    pub fn key_down(&mut self, key: &str, modified: bool) -> bool {
        if !self.focused || modified || self.drag.is_some() {
            return false;
        }
        let key = match (self.reversed, key) {
            (true, "ArrowLeft") => "ArrowRight",
            (true, "ArrowRight") => "ArrowLeft",
            _ => key,
        };
        self.model.resize_key(key)
    }

    /// Try to capture a primary press. A duplicate or competing press cannot
    /// replace an active gesture.
    pub fn pointer_down(&mut self, pointer: P, point: Point) -> bool {
        let Some(placement) = self.placement else {
            return false;
        };
        if self.drag.is_some()
            || !self
                .regions()
                .and_then(|r| r.divider_hit)
                .is_some_and(|r| rect_contains(r, point))
        {
            return false;
        }
        self.focused = true;
        self.drag = Some(Drag {
            pointer,
            origin: self.coordinate(point),
            primary: self.model.sizes()[0],
            span: f64::from(placement.span),
        });
        true
    }

    pub fn owns_pointer(&self, pointer: &P) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|drag| &drag.pointer == pointer)
    }

    /// Apply total displacement since the press, including beyond the splitter.
    pub fn pointer_moved(&mut self, pointer: &P, point: Point) -> bool {
        let Some(drag) = self.drag.as_ref().filter(|drag| &drag.pointer == pointer) else {
            return false;
        };
        let delta = (self.coordinate(point) - drag.origin) * 100.0 / drag.span;
        self.model
            .set_primary(drag.primary + if self.reversed { -delta } else { delta });
        true
    }

    pub fn pointer_up(&mut self, pointer: &P) -> bool {
        if !self.owns_pointer(pointer) {
            return false;
        }
        self.drag = None;
        true
    }

    pub fn pointer_cancelled(&mut self, pointer: &P) -> bool {
        self.owns_pointer(pointer) && self.cancel_drag()
    }

    /// Roll back any preview on window focus loss or a change of coordinate
    /// space. The host can clear keyboard focus separately.
    pub fn cancel_drag(&mut self) -> bool {
        if let Some(drag) = self.drag.take() {
            self.model.set_primary(drag.primary);
            true
        } else {
            false
        }
    }

    /// Paint visible panels in separate clip scopes, then the divider.
    /// Keep panel content state in the host independently of paint calls.
    ///
    /// The divider is the raw `--border` token, which is exact on a
    /// `BlendSpace::SrgbDirect` target. A host that knows its target uses
    /// [`Self::paint_for_blend_space`] instead (#1240).
    pub fn paint(
        &self,
        scene: &mut Scene,
        theme: &WgpuTheme,
        panel: impl FnMut(&mut Scene, usize, Rect),
    ) {
        self.paint_with_target(scene, theme, None, panel);
    }

    /// [`Self::paint`], with the translucent divider solved for `blend_space`
    /// over `backdrop`, the colour under the divider (#1240).
    pub fn paint_for_blend_space(
        &self,
        scene: &mut Scene,
        theme: &WgpuTheme,
        blend_space: super::BlendSpace,
        backdrop: Color,
        panel: impl FnMut(&mut Scene, usize, Rect),
    ) {
        self.paint_with_target(scene, theme, Some((blend_space, backdrop)), panel);
    }

    fn paint_with_target(
        &self,
        scene: &mut Scene,
        theme: &WgpuTheme,
        target: Option<(super::BlendSpace, Color)>,
        mut panel: impl FnMut(&mut Scene, usize, Rect),
    ) {
        let Some(regions) = self.regions() else {
            return;
        };
        for (index, clip) in regions.panel_clips.into_iter().enumerate() {
            if let Some(clip) = clip {
                scene.push_clip(clip);
                panel(scene, index, regions.panels[index]);
                scene.pop_clip();
            }
        }
        if let Some(clip) = regions.divider_hit {
            scene.push_clip(clip);
            let divider = regions.divider;
            let line = self.slice(divider, (DIVIDER_EXTENT - 1.0) / 2.0, 1.0);
            let center = divider.center();
            let (width, height) = match self.model.orientation() {
                ResizableOrientation::Horizontal => (6.0, divider.size.height.min(28.0)),
                ResizableOrientation::Vertical => (divider.size.width.min(28.0), 6.0),
            };
            let grip = Rect::new(
                Point::new(center.x - width / 2.0, center.y - height / 2.0),
                Size::new(width, height),
            );
            let line_color = target.map_or(theme.tokens.border, |(space, backdrop)| {
                crate::theme::stroke_for_blend_space(
                    theme.tokens.border,
                    Color::TRANSPARENT,
                    backdrop,
                    space,
                )
            });
            quad(scene, line, line_color, 0.0);
            if self.focused || self.drag.is_some() {
                let ring = theme.tokens.primary_ring.multiply_alpha(0.5);
                let ring =
                    target.map_or(ring, |(space, backdrop)| halo_color(ring, backdrop, space));
                emit_focus_ring(scene, grip, 3.0, ring);
            }
            quad(scene, grip, theme.body_style().color, 3.0);
            scene.pop_clip();
        }
    }

    fn divider_visible(&self) -> bool {
        self.regions()
            .is_some_and(|regions| regions.divider_hit.is_some())
    }

    fn extent(&self, size: Size) -> f32 {
        match self.model.orientation() {
            ResizableOrientation::Horizontal => size.width,
            ResizableOrientation::Vertical => size.height,
        }
    }

    fn coordinate(&self, point: Point) -> f64 {
        f64::from(match self.model.orientation() {
            ResizableOrientation::Horizontal => point.x,
            ResizableOrientation::Vertical => point.y,
        })
    }

    fn slice(&self, rect: Rect, offset: f32, extent: f32) -> Rect {
        match self.model.orientation() {
            ResizableOrientation::Horizontal => Rect::new(
                Point::new(rect.origin.x + offset, rect.origin.y),
                Size::new(extent, rect.size.height),
            ),
            ResizableOrientation::Vertical => Rect::new(
                Point::new(rect.origin.x, rect.origin.y + offset),
                Size::new(rect.size.width, extent),
            ),
        }
    }
}

fn valid_rect(rect: Rect) -> bool {
    rect.origin.x.is_finite()
        && rect.origin.y.is_finite()
        && rect.width_end().is_finite()
        && rect.height_end().is_finite()
        && rect.size.width > 0.0
        && rect.size.height > 0.0
}

fn quad(scene: &mut Scene, rect: Rect, fill: Color, radius: f32) {
    scene.quad(Quad {
        rect,
        fill,
        corner_radii: CornerRadii::all(radius),
        stroke: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Primitive;
    use mikui_core::headless::PanelLimits;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(Point::new(x, y), Size::new(w, h))
    }

    fn split(axis: ResizableOrientation, reversed: bool) -> WgpuResizable<u8> {
        WgpuResizable::new(
            Resizable::new(
                axis,
                40.0,
                PanelLimits {
                    min: 10.0,
                    max: 90.0,
                },
                PanelLimits {
                    min: 30.0,
                    max: 80.0,
                },
            )
            .unwrap(),
            reversed,
        )
    }

    #[test]
    fn panels_use_the_space_left_by_the_divider_and_keep_logical_order() {
        let bounds = rect(10.0, 20.0, 224.0, 124.0);
        for (axis, reversed, panels, divider) in [
            (
                ResizableOrientation::Horizontal,
                false,
                [
                    rect(10.0, 20.0, 80.0, 124.0),
                    rect(114.0, 20.0, 120.0, 124.0),
                ],
                rect(90.0, 20.0, 24.0, 124.0),
            ),
            (
                ResizableOrientation::Horizontal,
                true,
                [
                    rect(154.0, 20.0, 80.0, 124.0),
                    rect(10.0, 20.0, 120.0, 124.0),
                ],
                rect(130.0, 20.0, 24.0, 124.0),
            ),
            (
                ResizableOrientation::Vertical,
                true,
                [rect(10.0, 20.0, 224.0, 40.0), rect(10.0, 84.0, 224.0, 60.0)],
                rect(10.0, 60.0, 224.0, 24.0),
            ),
        ] {
            let mut split = split(axis, reversed);
            split.set_bounds(bounds, bounds);
            let regions = split.regions().unwrap();
            assert_eq!(regions.panels, panels);
            assert_eq!(regions.panel_clips, panels.map(Some));
            assert_eq!(regions.divider_hit, Some(divider));
        }
    }

    #[test]
    fn drag_uses_one_pointer_and_press_relative_displacement() {
        for (axis, rtl, offset) in [
            (
                ResizableOrientation::Horizontal,
                false,
                Point::new(40.0, 400.0),
            ),
            (
                ResizableOrientation::Horizontal,
                true,
                Point::new(-40.0, 400.0),
            ),
            (
                ResizableOrientation::Vertical,
                false,
                Point::new(400.0, 40.0),
            ),
        ] {
            let mut split = split(axis, rtl);
            let bounds = rect(0.0, 0.0, 224.0, 224.0);
            split.set_bounds(bounds, bounds);
            let start = split.regions().unwrap().divider.center();
            let travel =
                |distance| Point::new(start.x + offset.x * distance, start.y + offset.y * distance);
            assert!(!split.pointer_down(1, Point::new(-1.0, -1.0)));
            assert!(split.pointer_down(1, start));
            assert!(!split.pointer_down(1, travel(0.1)));
            assert!(!split.pointer_down(2, start));
            assert!(!split.pointer_moved(&2, travel(4.0)));
            assert!(!split.pointer_up(&2));
            assert!(!split.pointer_cancelled(&2));
            assert!(!split.key_down("End", false));
            assert!(split.pointer_moved(&1, travel(4.0)));
            assert_eq!(split.model().sizes(), [70.0, 30.0]);
            assert!(split.pointer_moved(&1, travel(-4.0)));
            assert_eq!(split.model().sizes(), [20.0, 80.0]);
            assert!(split.pointer_moved(&1, travel(1.0)));
            assert_eq!(split.model().sizes(), [60.0, 40.0]);
            assert!(split.pointer_cancelled(&1));
            assert_eq!(split.model().sizes(), [40.0, 60.0]);
            assert!(!split.pointer_up(&1));
            assert!(split.pointer_down(2, start));
            assert!(split.pointer_moved(&2, travel(1.0)));
            assert!(split.pointer_up(&2));
            assert_eq!(split.model().sizes(), [60.0, 40.0]);
        }
    }

    #[test]
    fn only_a_focused_divider_handles_unmodified_keys_on_its_axis() {
        for (axis, rtl, grow, cross_axis) in [
            (
                ResizableOrientation::Horizontal,
                false,
                "ArrowRight",
                "ArrowUp",
            ),
            (
                ResizableOrientation::Horizontal,
                true,
                "ArrowLeft",
                "ArrowUp",
            ),
            (
                ResizableOrientation::Vertical,
                false,
                "ArrowDown",
                "ArrowRight",
            ),
        ] {
            let bounds = rect(0.0, 0.0, 224.0, 224.0);
            let mut split = split(axis, rtl);
            split.set_bounds(bounds, bounds);
            assert!(!split.key_down(grow, false));
            split.set_focused(true);
            assert!(!split.key_down(grow, true));
            assert!(!split.key_down(cross_axis, false));
            assert!(!split.key_down("Tab", false));
            assert!(split.key_down(grow, false));
            assert_eq!(split.model().sizes(), [45.0, 55.0]);
            assert!(split.key_down("Home", false));
            assert_eq!(split.model().sizes(), [20.0, 80.0]);
            assert!(split.key_down("End", false));
            assert!(split.key_down(grow, false));
            assert_eq!(split.model().sizes(), [70.0, 30.0]);
        }
    }

    #[test]
    fn clips_match_panel_paint_and_divider_input() {
        let mut split = split(ResizableOrientation::Horizontal, false);
        let bounds = rect(10.0, 0.0, 224.0, 100.0);
        let clip = rect(40.0, 20.0, 140.0, 60.0);
        split.set_bounds(bounds, clip);
        let regions = split.regions().unwrap();
        assert_eq!(
            regions.panel_clips,
            [
                Some(rect(40.0, 20.0, 50.0, 60.0)),
                Some(rect(114.0, 20.0, 66.0, 60.0))
            ]
        );
        assert_eq!(regions.divider_hit, Some(rect(90.0, 20.0, 24.0, 60.0)));
        assert!(!split.pointer_down(1, Point::new(100.0, 19.0)));
        assert!(split.pointer_down(1, Point::new(100.0, 20.0)));
        let mut scene = Scene::new(Size::new(300.0, 100.0));
        let mut panels = Vec::new();
        split.paint(&mut scene, &WgpuTheme::default(), |scene, index, panel| {
            panels.push((index, panel));
            quad(scene, bounds, Color::rgb(1.0, 0.0, 0.0), 0.0);
        });
        assert_eq!(panels, [(0, regions.panels[0]), (1, regions.panels[1])]);
        assert!(matches!(&scene.primitives[..7], [
            Primitive::PushClip(first), Primitive::Quad(_), Primitive::PopClip,
            Primitive::PushClip(last), Primitive::Quad(_), Primitive::PopClip,
            Primitive::PushClip(divider)
        ] if [Some(*first), Some(*last)] == regions.panel_clips && Some(*divider) == regions.divider_hit));
        assert!(matches!(scene.primitives.last(), Some(Primitive::PopClip)));
    }

    #[test]
    fn clip_changes_preserve_capture_without_exposing_hidden_hit_regions() {
        let mut split = split(ResizableOrientation::Horizontal, false);
        let bounds = rect(0.0, 0.0, 224.0, 100.0);
        split.set_bounds(bounds, bounds);
        let start = split.regions().unwrap().divider.center();
        assert!(split.pointer_down(1, start));
        assert!(split.pointer_moved(&1, Point::new(start.x + 20.0, start.y)));

        split.set_bounds(bounds, rect(0.0, 100.0, 224.0, 100.0));
        assert!(split.regions().is_none());
        assert!(split.owns_pointer(&1));
        assert_eq!(split.model().sizes(), [50.0, 50.0]);
        assert!(split.pointer_cancelled(&1));
        assert_eq!(split.model().sizes(), [40.0, 60.0]);
        assert!(!split.pointer_down(2, start));

        split.set_bounds(bounds, bounds);
        assert!(split.pointer_down(2, start));
    }

    #[test]
    fn resize_and_unmount_drop_stale_geometry_and_roll_back_preview() {
        let mut split = split(ResizableOrientation::Horizontal, false);
        let bounds = rect(0.0, 0.0, 224.0, 100.0);
        split.set_bounds(bounds, bounds);
        let origin = split.regions().unwrap().divider.center();
        assert!(split.pointer_down(1, origin));
        split.pointer_moved(&1, Point::new(origin.x + 20.0, origin.y));
        split.set_bounds(bounds, bounds);
        assert!(split.owns_pointer(&1));
        assert_eq!(split.model().sizes(), [50.0, 50.0]);
        let larger = rect(0.0, 0.0, 424.0, 100.0);
        split.set_bounds(larger, larger);
        assert!(!split.pointer_up(&1));
        assert_eq!(split.model().sizes(), [40.0, 60.0]);
        assert_eq!(split.regions().unwrap().panels[0].size.width, 160.0);
        assert!(!split.pointer_down(2, origin));
        let new_origin = split.regions().unwrap().divider.center();
        assert!(split.pointer_down(2, new_origin));
        split.pointer_moved(&2, Point::new(new_origin.x + 40.0, new_origin.y));
        assert!(split.pointer_up(&2));
        split.unmount();
        assert!(split.regions().is_none());
        assert!(!split.is_focused());
        assert!(!split.key_down("Home", false));
        split.set_bounds(larger, larger);
        assert_eq!(split.model().sizes(), [50.0, 50.0]);
        for invalid in [
            rect(0.0, 0.0, 24.0, 100.0),
            rect(f32::NAN, 0.0, 224.0, 100.0),
            rect(0.0, 0.0, 224.0, f32::INFINITY),
            rect(0.0, 200.0, 224.0, 100.0),
        ] {
            split.set_bounds(invalid, larger);
            assert!(split.regions().is_none());
            split.paint(
                &mut Scene::new(larger.size),
                &WgpuTheme::default(),
                |_, _, _| panic!("hidden panel"),
            );
        }
    }

    #[test]
    fn zero_sized_panels_and_clipped_dividers_have_no_hit_region() {
        let bounds = rect(0.0, 0.0, 224.0, 100.0);
        let model = Resizable::new(
            ResizableOrientation::Horizontal,
            0.0,
            PanelLimits { min: 0.0, max: 0.0 },
            PanelLimits::default(),
        )
        .unwrap();
        let mut split = WgpuResizable::new(model, false);
        split.set_bounds(bounds, bounds);
        assert_eq!(split.regions().unwrap().panel_clips[0], None);
        split.set_focused(true);
        assert!(split.key_down("End", false));
        assert_eq!(split.model().sizes(), [0.0, 100.0]);

        split.set_bounds(bounds, rect(30.0, 0.0, 100.0, 100.0));
        assert_eq!(split.regions().unwrap().divider_hit, None);
        assert!(!split.is_focused());
        assert!(!split.pointer_down(1, Point::new(12.0, 50.0)));
        assert!(!split.key_down("Home", false));
    }
}
