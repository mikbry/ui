//! One clock per scene for the retained animations, driven by the existing winit
//! deadline or host frame. Updating the retained transforms avoids relayout or a
//! tree mutation per frame.
use std::time::{Duration, Instant};

use mikui_runtime::animation::reduced_motion;

use crate::fade::Fade;
use crate::render::{apply_transform_primitive, transform_clip_radii, transform_clip_rect};
use crate::tessellation::clamp_corner_radii;
use crate::types::{ActiveTransform, CornerRadii, Point, Primitive, Rect, Scene, Size};

const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);

/// What a retained transform does over time.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Motion {
    /// The Spinner turns. Its ink stays between these radii about the pivot.
    Ring { inner: f32, outer: f32 },
    /// The opacity of a filled rectangle changes.
    Fade {
        rect: Rect,
        fade: Fade,
        animation: &'static mikui_style::motion::Animation,
    },
}

#[derive(Default)]
pub(super) struct Animations {
    slots: Vec<(usize, Motion)>,
    anchor: Option<Instant>,
    next: Option<Instant>,
    /// When a transition is owed its next frame. That frame walks the tree.
    moving: Option<Instant>,
    /// Whether the last sample was taken under reduced motion.
    still: bool,
}

// A vertical strip can reach furthest into a rounded corner at the x
// closest to the arc center. Keep the center fixed as the mask feathers.
fn corner_inset(radius: f32, distance_from_edge: f32, feather: f32) -> f32 {
    let dx = (radius - distance_from_edge).max(0.0);
    let r = radius + feather;
    radius - (r * r - dx * dx).max(0.0).sqrt()
}

struct Sweep {
    center: Point,
    inner: f32,
    outer: f32,
    feather: f32,
}

impl Sweep {
    // Intersect the vertical ranges admitted by *all* masks over the same
    // x interval. Each range encloses the entire arc in that strip, including
    // crossings between masks and extrema between the strip endpoints.
    fn reaches(
        &self,
        strip: Rect,
        clips: &[(Rect, Option<CornerRadii>)],
        splits: &mut usize,
        depth: u8,
    ) -> bool {
        let mut top = strip.origin.y;
        let mut bottom = strip.height_end();
        let mut rounded = false;
        for &(rect, radii) in clips {
            let Some(radii) = radii else { continue };
            let r = clamp_corner_radii(rect, radii);
            // The straight part of a mask adds nothing to the scissor.
            if (strip.origin.x >= rect.origin.x + r.top_left.max(r.bottom_left)
                && strip.width_end() <= rect.width_end() - r.top_right.max(r.bottom_right))
                || (top >= rect.origin.y + r.top_left.max(r.top_right)
                    && bottom <= rect.height_end() - r.bottom_left.max(r.bottom_right))
            {
                continue;
            }
            rounded = true;
            let left = strip.width_end() - rect.origin.x;
            let right = rect.width_end() - strip.origin.x;
            let inset = |a, b| {
                corner_inset(a, left, self.feather).max(corner_inset(b, right, self.feather))
            };
            top = top.max(rect.origin.y + inset(r.top_left, r.top_right));
            bottom = bottom.min(rect.height_end() - inset(r.bottom_left, r.bottom_right));
            if top > bottom {
                return false;
            }
        }

        let dx = (strip.center().x - self.center.x).abs();
        let dy = ((top + bottom) * 0.5 - self.center.y).abs();
        let w = strip.size.width * 0.5;
        let h = (bottom - top) * 0.5;
        if (dx + w).hypot(dy + h) < self.inner
            || (dx - w).max(0.0).hypot((dy - h).max(0.0)) > self.outer
        {
            return false;
        }

        // Rectangular clips are exact already. Refine ambiguous rounded
        // strips only at mount, with fixed work and stack limits. Any
        // unresolved strip keeps the animation alive.
        if !rounded || *splits == 0 || depth == 0 {
            return true;
        }
        *splits -= 1;
        let half = |x| Rect::new(Point::new(x, top), Size::new(w, bottom - top));
        self.reaches(half(strip.origin.x), clips, splits, depth - 1)
            || self.reaches(half(strip.center().x), clips, splits, depth - 1)
    }
}

// Node transforms rotate and uniformly scale the entire swept ring.
fn visible(
    pivot: Point,
    (inner, outer): (f32, f32),
    active: ActiveTransform,
    viewport: Rect,
    clips: &[(Rect, Option<CornerRadii>)],
    pixel: f32,
) -> bool {
    let center = active.affine.apply(pivot);
    let scale = active.affine.a.hypot(active.affine.b);
    let (inner, outer) = (inner * scale, outer * scale);
    if outer <= 0.0 {
        return false;
    }
    // clip_mask_coverage fades over one physical pixel. A rotated stroke
    // can reach half a pixel diagonal beyond its mathematical boundary.
    let fringe = pixel * std::f32::consts::FRAC_1_SQRT_2;
    let sweep = Sweep {
        center,
        inner: inner - fringe,
        outer: outer + fringe,
        feather: pixel * 0.5,
    };
    let bounds = Rect::new(center, Size::new(0.0, 0.0)).expand(sweep.outer);
    reaches_screen(sweep, bounds, active, viewport, clips)
}

// A rectangle is the same question with no hole and no outer edge.
fn rect_visible(
    rect: Rect,
    active: ActiveTransform,
    viewport: Rect,
    clips: &[(Rect, Option<CornerRadii>)],
    pixel: f32,
) -> bool {
    let bounds = transform_clip_rect(rect, Some(&active));
    let sweep = Sweep {
        center: bounds.center(),
        inner: 0.0,
        outer: f32::INFINITY,
        feather: pixel * 0.5,
    };
    reaches_screen(sweep, bounds, active, viewport, clips)
}

// Whether any of `sweep`, within `bounds`, survives the opacity, the scissor
// and the masks.
fn reaches_screen(
    sweep: Sweep,
    bounds: Rect,
    active: ActiveTransform,
    viewport: Rect,
    clips: &[(Rect, Option<CornerRadii>)],
) -> bool {
    if active.opacity <= 0.0 {
        return false;
    }
    let scissor = clips
        .iter()
        .fold(viewport, |area, (rect, _)| area.intersect(*rect));
    if scissor.size.width <= 0.0 || scissor.size.height <= 0.0 {
        return false;
    }

    // GPU scissors round outwards, admitting pixel centers up to half
    // a pixel beyond the logical clip. The viewport itself is hard.
    let overlap = scissor
        .expand(sweep.feather)
        .intersect(viewport)
        .intersect(bounds);
    const MAX_SPLITS: usize = 128;
    const MAX_DEPTH: u8 = 16;
    let mut splits = MAX_SPLITS;
    overlap.size.width > 0.0
        && overlap.size.height > 0.0
        && sweep.reaches(overlap, clips, &mut splits, MAX_DEPTH)
}

impl Animations {
    pub(super) fn mount(
        &mut self,
        slots: Vec<(usize, Motion)>,
        scene: &mut Scene,
        pixel: f32,
        now: Instant,
    ) {
        // Slots arrive in paint order. Advance once through the scene up to
        // the last marker, retaining only indices for subsequent ticks.
        self.slots.clear();
        let viewport = Rect::new(Point::new(0.0, 0.0), scene.viewport);
        let mut transforms = Vec::new();
        let mut clips = Vec::new();
        let mut cursor = 0;
        for (slot, motion) in slots {
            for primitive in &scene.primitives[cursor..slot] {
                match primitive {
                    Primitive::PushTransform(_) | Primitive::PopTransform => {
                        apply_transform_primitive(primitive, &mut transforms);
                    }
                    Primitive::PushClip(rect) => {
                        clips.push((transform_clip_rect(*rect, transforms.last()), None));
                    }
                    Primitive::PushClipRounded(rect, radii) => {
                        let rect = transform_clip_rect(*rect, transforms.last());
                        let radii = transform_clip_radii(*radii, transforms.last());
                        clips.push((rect, Some(radii)));
                    }
                    // TextField selection passes inherit the logical clip.
                    Primitive::PushSelectionPass(..) => clips.push((viewport, None)),
                    Primitive::PopClip => {
                        clips.pop();
                    }
                    _ => {}
                }
            }
            cursor = slot;
            let active = transforms
                .last()
                .copied()
                .unwrap_or(ActiveTransform::IDENTITY);
            if let Primitive::PushTransform(t) = scene.primitives[slot] {
                let seen = match motion {
                    Motion::Ring { inner, outer } => {
                        visible(t.pivot, (inner, outer), active, viewport, &clips, pixel)
                    }
                    Motion::Fade { rect, .. } => {
                        rect_visible(rect, active, viewport, &clips, pixel)
                    }
                };
                if seen {
                    self.slots.push((slot, motion));
                }
            }
        }
        if self.slots.is_empty() {
            *self = Self::default();
            return;
        }
        self.sample(scene, now);
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.next.into_iter().chain(self.moving).min()
    }

    /// Note whether the scene just built still has something on its way.
    pub(super) fn set_moving(&mut self, running: bool, now: Instant) {
        self.moving = running.then_some(now + FRAME);
    }

    /// Whether the tree has to be walked again for a transition. A change of
    /// the motion preference is painted at once.
    pub(super) fn motion_due(&self, now: Instant) -> bool {
        self.moving.is_some_and(|at| now >= at || reduced_motion())
    }

    pub(super) fn tick(&mut self, scene: &mut Scene, now: Instant) -> bool {
        if self.slots.is_empty() {
            return false;
        }
        // A live preference change must paint the neutral frame once,
        // even if the previous frame's deadline hasn't arrived.
        let due = self.next.is_some_and(|at| now >= at);
        if !due && self.still == reduced_motion() {
            return false;
        }
        self.sample(scene, now);
        true
    }

    fn sample(&mut self, scene: &mut Scene, now: Instant) {
        let start = *self.anchor.get_or_insert(now);
        let elapsed = now.saturating_duration_since(start);
        self.still = reduced_motion();
        let rotation = if self.still {
            0.0
        } else {
            crate::components::spinner::rotation(elapsed)
        };
        let mut running = false;
        for &(slot, motion) in &self.slots {
            let Some(Primitive::PushTransform(transform)) = scene.primitives.get_mut(slot) else {
                continue;
            };
            match motion {
                Motion::Ring { .. } => {
                    transform.rotation = rotation;
                    running |= !self.still;
                }
                Motion::Fade {
                    fade, animation, ..
                } => {
                    // The element's own opacity, which a still frame keeps.
                    let opacity = if self.still {
                        1.0
                    } else {
                        animation.value_at(elapsed, 1.0)
                    };
                    transform.opacity = fade.painted(opacity);
                    running |= !self.still && !animation.finished_at(elapsed);
                }
            }
        }
        self.next = running.then_some(now + FRAME);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::spinner::swept_radii;
    use crate::{WgpuApp, WgpuRendererRegistry, WgpuTheme};
    use mikui_core::components::Spinner;
    use mikui_core::components::{Mikui, View};
    use std::f32::consts::TAU;

    fn ring(unit: f32) -> Motion {
        let (inner, outer) = swept_radii(unit);
        Motion::Ring { inner, outer }
    }

    /// One stroke in Lucide's frame, so that a test chooses where the ink is.
    fn glyph(d: &str) -> mikui_runtime::IconDocument {
        mikui_svg::parse_svg(&format!(
            r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="{d}"/></svg>"#
        ))
        .unwrap()
        .into()
    }

    /// The generated turn after `ms`, in radians.
    fn measured(ms: u64) -> f32 {
        use mikui_style::measured::shadcn_nova::spinner::ROOT_ANGLE;
        ROOT_ANGLE
            .value_at(Duration::from_millis(ms), 0.0)
            .to_radians()
    }

    fn indices(animations: &Animations) -> Vec<usize> {
        animations.slots.iter().map(|&(slot, _)| slot).collect()
    }

    #[test]
    fn spinner_turns_by_the_measured_angle() {
        use mikui_style::measured::shadcn_nova::spinner::ROOT_ANGLE;

        let core = Mikui::new().child(Spinner::new());
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(64, 64, 1.0);
        assert!(app.update_frame());
        let anchor = app.animations.anchor.unwrap();
        let turn = ROOT_ANGLE.duration;
        // Also after many hours.
        for passed in [Duration::ZERO, turn * 36_000] {
            for eighths in [1, 4, 7, 8] {
                let at = anchor + passed + turn * eighths / 8;
                app.animations.tick(&mut app.scene, at);
                let slot = app.animations.slots[0].0;
                let Primitive::PushTransform(t) = app.scene.primitives[slot] else {
                    panic!()
                };
                let expected = TAU * (eighths % 8) as f32 / 8.0;
                assert!((t.rotation - expected).abs() < 0.001, "{eighths}: {t:?}");
            }
        }
    }

    #[test]
    fn spinner_frame_demand_follows_scaled_paint_bounds() {
        let _lock = crate::transitions::tests::preference();
        for (scale, class, visible) in [
            (1.0, "", true),
            (2.0, "", false),
            (0.5, "mt-20", true),
            // At 1.8x the 12 px radius square overlaps the viewport by
            // 0.8 px on both axes, but the center is 15.84 px from (0, 0).
            (1.8, "", false),
            // Only the outside of the stroke reaches the same corner.
            (1.65, "", true),
        ] {
            let mut core = Mikui::new().child(Spinner::new().class(class));
            let root = core.tree().root();
            core.tree_mut().set_scale(root, scale);
            let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
            app.set_surface_size(64, 64, 1.0);
            assert!(app.update_frame());
            assert_eq!(
                app.animations.deadline().is_some(),
                visible,
                "scale {scale}"
            );
            let later = Instant::now() + FRAME;
            assert_eq!(
                app.animations.tick(&mut app.scene, later),
                visible,
                "scale {scale}"
            );
        }
    }

    #[test]
    fn spinner_sweep_must_reach_the_common_clip() {
        let viewport = Rect::new(Point::new(0.0, 0.0), Size::new(64.0, 64.0));
        let reaches = |x, clips: &[_]| {
            visible(
                Point::new(x, x),
                swept_radii(1.0),
                ActiveTransform::IDENTITY,
                viewport,
                clips,
                0.0,
            )
        };
        let rect = |x, y, side| Rect::new(Point::new(x, y), Size::new(side, side));

        // Each scissor alone admits paint, but their shared corner misses.
        let right = (rect(24.0, 0.0, 40.0), None);
        let bottom = (rect(0.0, 24.0, 40.0), None);
        assert!(reaches(16.0, &[right]));
        assert!(reaches(16.0, &[bottom]));
        assert!(!reaches(16.0, &[right, bottom]));
        assert!(reaches(17.0, &[right, bottom]));

        let rounded = (rect(20.0, 20.0, 24.0), Some(CornerRadii::all(12.0)));
        assert!(!reaches(16.0, &[rounded]));
        assert!(reaches(16.5, &[rounded]));

        // A clip inside the hole stays empty at every angle.
        assert!(!reaches(16.0, &[(rect(12.0, 12.0, 8.0), None)]));
        assert!(reaches(16.0, &[(rect(10.0, 10.0, 12.0), None)]));
    }

    #[test]
    fn spinner_scroll_mask_inside_the_hole_suspends_until_the_stroke_returns() {
        let _lock = crate::transitions::tests::preference();
        use mikui_core::components::ScrollArea;
        let core = Mikui::new().child(
            ScrollArea::new().class("w-7 h-7").child(
                View::new()
                    .class("flex flex-col items-center w-6")
                    .child(Spinner::new().class("w-12 h-12")),
            ),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let mut theme = WgpuTheme::default();
        theme.tokens.spacing.radius_card = 14.0;
        theme.tokens.spacing.stroke_width_hairline = 2.0;
        app.set_theme(theme);
        app.set_surface_size(64, 64, 1.0);
        assert!(app.update_frame());
        let area = app.scroll_area_ids()[0];

        // Center the 48 px Spinner behind the 24 px circular content mask.
        // Moving it 6 px exposes part of the stroke through the same mask.
        for (scroll, visible) in [(12.0, false), (-6.0, true), (6.0, false)] {
            assert!(app.scroll_area_by(area, scroll));
            assert_eq!(app.on_about_to_wait_tick().is_some(), visible);
            assert_eq!(
                app.animations.tick(&mut app.scene, Instant::now() + FRAME),
                visible
            );
        }
    }

    #[test]
    fn spinner_sleeps_inside_the_intersection_of_two_scroll_masks() {
        let _lock = crate::transitions::tests::preference();
        use mikui_core::components::ScrollArea;

        let inner = ScrollArea::new().class("w-8 h-8 shrink-0").child(
            View::new()
                .class("flex flex-col items-center w-6")
                .child(Spinner::new().class("w-12 h-12")),
        );
        let spacer = || View::new().class("w-2 h-2 shrink-0");
        let core = Mikui::new().child(
            ScrollArea::new().class("w-8 h-8").child(
                View::new().class("flex w-20").child(spacer()).child(
                    View::new()
                        .class("flex flex-col w-8 shrink-0")
                        .child(spacer())
                        .child(inner),
                ),
            ),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let mut theme = WgpuTheme::default();
        theme.tokens.spacing.radius_card = 16.0;
        theme.tokens.spacing.stroke_width_hairline = 0.0;
        app.set_theme(theme);
        app.set_surface_size(512, 512, 8.0);
        assert!(app.update_frame());
        let area = app.scroll_area_ids()[1];

        // At (20, 20) the most distant points shared by both disks
        // are their crossings, sqrt(16² - 4² - 4²) from the pivot.
        for (scroll, visible) in [(12.0, false), (-4.0, true), (4.0, false)] {
            assert!(app.scroll_area_by(area, scroll));
            assert_eq!(app.on_about_to_wait_tick().is_some(), visible);
            assert_eq!(
                app.animations.tick(&mut app.scene, Instant::now() + FRAME),
                visible
            );
        }
    }

    #[test]
    fn spinner_sleeps_when_the_viewport_only_admits_a_cap_inside_the_hole() {
        let _lock = crate::transitions::tests::preference();
        use mikui_core::components::ScrollArea;

        let core = Mikui::new().child(
            View::new()
                .class("flex w-20")
                .child(View::new().class("w-6 h-9 shrink-0"))
                .child(
                    ScrollArea::new().class("w-9 h-9 shrink-0").child(
                        View::new()
                            .class("flex flex-col items-center w-2")
                            .child(Spinner::new().class("w-12 h-12")),
                    ),
                ),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let mut theme = WgpuTheme::default();
        theme.tokens.spacing.radius_card = 18.0;
        theme.tokens.spacing.stroke_width_hairline = 2.0;
        app.set_theme(theme);
        app.set_surface_size(32, 64, 1.0);
        assert!(app.update_frame());
        assert!(app.scroll_area_by(app.scroll_area_ids()[0], 8.0));

        // The disk at (42, 18) is cropped at x = 32. Widening the viewport
        // exposes the stroke without moving the Spinner at (30, 18).
        for (width, visible) in [(32, false), (40, true), (32, false)] {
            app.set_surface_size(width, 64, 1.0);
            assert!(app.update_frame());
            assert_eq!(app.animations.deadline().is_some(), visible);
        }
    }

    #[test]
    fn spinner_hole_respects_individual_and_nested_rounded_corners() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(24.0, 24.0));
        let reaches = |center, clips: &[_]| {
            visible(
                center,
                swept_radii(2.0),
                ActiveTransform::IDENTITY,
                rect,
                clips,
                0.0,
            )
        };
        let center = rect.center();
        let circle = (rect, Some(CornerRadii::all(12.0)));
        assert!(!reaches(center, &[circle]));
        assert!(!reaches(center, &[(rect, Some(CornerRadii::all(100.0)))]));
        assert!(reaches(center, &[(rect, None)]));
        assert!(reaches(center, &[(rect, Some(CornerRadii::all(0.0)))]));

        // The diagonal arc escapes even though both endpoints stay inside.
        let offset = (swept_radii(2.0).0 - 12.0) * 0.75;
        assert!(reaches(Point::new(12.0 - offset, 12.0 - offset), &[circle]));

        // Each mask admits a different square corner. Neither survives both.
        let top = (
            rect,
            Some(CornerRadii {
                top_left: 0.0,
                ..CornerRadii::all(12.0)
            }),
        );
        let bottom = (
            rect,
            Some(CornerRadii {
                bottom_right: 0.0,
                ..CornerRadii::all(12.0)
            }),
        );
        assert!(reaches(center, &[top]));
        assert!(reaches(center, &[bottom]));
        assert!(!reaches(center, &[top, bottom]));
        let right = (
            Rect::new(Point::new(12.0, 0.0), Size::new(12.0, 24.0)),
            None,
        );
        assert!(!reaches(center, &[top, right]));
        assert!(reaches(center, &[bottom, right]));
    }

    #[test]
    fn spinner_keeps_possible_antialias_coverage_after_transform() {
        let _lock = crate::transitions::tests::preference();
        use crate::types::NodeTransform;
        let mut scene = Scene::new(Size::new(64.0, 64.0));
        let transform = NodeTransform {
            pivot: Point::new(32.0, 32.0),
            rotation: TAU / 4.0,
            scale: 2.0,
            opacity: 1.0,
        };
        scene.push_transform(transform);
        scene.push_clip_rounded(
            Rect::new(Point::new(24.5, 24.5), Size::new(15.0, 15.0)),
            CornerRadii::all(7.5),
        );
        let slot = scene.primitives.len();
        scene.push_transform(NodeTransform {
            scale: 1.0,
            rotation: 0.0,
            ..transform
        });
        scene.pop_transform();
        scene.pop_clip();
        scene.pop_transform();

        // The transformed mask has radius 15. Only the combined fringes
        // of mask and stroke can bridge the gap at one physical px per unit.
        let mut spinners = Animations::default();
        for (pixel, expected) in [(1.0, true), (0.125, false)] {
            spinners.mount(vec![(slot, ring(1.0))], &mut scene, pixel, Instant::now());
            assert_eq!(spinners.deadline().is_some(), expected);
        }
    }

    #[test]
    fn spinner_keeps_uncertain_strips_when_the_budget_runs_out() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(24.0, 24.0));
        let sweep = Sweep {
            center: rect.center(),
            inner: 16.0,
            outer: 20.0,
            feather: 0.0,
        };
        let clips = [(rect, Some(CornerRadii::all(12.0)))];
        let mut splits = 1;
        assert!(sweep.reaches(rect, &clips, &mut splits, 16));
        assert_eq!(splits, 0);
        let mut splits = 128;
        assert!(!sweep.reaches(rect, &clips, &mut splits, 16));
    }

    #[test]
    fn spinner_slots_respect_nested_transforms_and_clip_scopes() {
        use crate::types::NodeTransform;
        let transform = |x, y| NodeTransform {
            pivot: Point::new(x, y),
            rotation: 0.0,
            scale: 1.0,
            opacity: 1.0,
        };
        let mut scene = Scene::new(Size::new(64.0, 64.0));
        let mut slots = Vec::new();
        let mut mark = |scene: &mut Scene, x, y| {
            let slot = scene.primitives.len();
            slots.push((slot, ring(0.1)));
            scene.push_transform(transform(x, y));
            scene.pop_transform();
            slot
        };
        scene.push_transform(NodeTransform {
            scale: 0.5,
            ..transform(32.0, 32.0)
        });
        // The clip lands at (16, 16)..(32, 32). Only the child rotates.
        scene.push_clip_rounded(
            Rect::new(Point::new(0.0, 0.0), Size::new(32.0, 32.0)),
            CornerRadii::all(12.0),
        );
        mark(&mut scene, 1.0, 1.0); // wholly in the cut-out corner
        scene.push_clip(Rect::new(Point::new(0.0, 0.0), Size::new(16.0, 24.0)));
        scene.push_transform(NodeTransform {
            rotation: TAU / 4.0,
            ..transform(16.0, 16.0)
        });
        mark(&mut scene, 8.0, 8.0); // rotates out of the left half
        let rotated = mark(&mut scene, 24.0, 24.0); // rotates into the left half

        // After rotation and scale the centers lie just beyond (24, 28).
        // Both squares overlap, but only the second stroke reaches it.
        mark(&mut scene, 24.8, 15.2);
        let partial = mark(&mut scene, 24.68, 15.32);
        scene.pop_transform();
        scene.pop_clip();

        // The nested circle has screen radius 6. Only the Spinner inherits
        // the additional scale and rotation, moving the second pivot 3 px.
        scene.push_clip_rounded(
            Rect::new(Point::new(4.0, 4.0), Size::new(24.0, 24.0)),
            CornerRadii::all(12.0),
        );
        scene.push_transform(NodeTransform {
            scale: 20.0,
            rotation: TAU / 4.0,
            ..transform(16.0, 16.0)
        });
        mark(&mut scene, 16.0, 16.0);
        let exposed = mark(&mut scene, 16.3, 16.0);
        scene.pop_transform();
        scene.pop_clip();

        scene.push_transform(NodeTransform {
            opacity: 0.0,
            ..transform(16.0, 16.0)
        });
        mark(&mut scene, 16.0, 16.0);
        scene.pop_transform();
        scene.push_transform(NodeTransform {
            scale: 0.0,
            ..transform(16.0, 16.0)
        });
        mark(&mut scene, 16.0, 16.0);
        scene.pop_transform();
        let sibling = mark(&mut scene, 24.0, 16.0);
        scene.pop_clip();
        scene.pop_transform();
        let outside = mark(&mut scene, 48.0, 48.0);

        let mut spinners = Animations::default();
        spinners.mount(slots, &mut scene, 0.0, Instant::now());
        assert_eq!(
            indices(&spinners),
            [rotated, partial, exposed, sibling, outside]
        );
    }

    #[cfg(feature = "gpu-tests")]
    #[test]
    fn spinner_gpu_arc_rotates_and_disappears_on_hide() {
        let backends = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
        let gpu = crate::OffscreenRenderer::with_backends(backends, 32, 32).unwrap();
        let core = Mikui::new().child(Spinner::new());
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(32, 32, 1.0);
        assert!(app.update_frame());
        let capture = |app: &WgpuApp| {
            crate::capture_scene_rgba(&gpu, app.scene(), app.text_system.as_ref(), None).unwrap()
        };
        let first = capture(&app);
        let start = app.animations.anchor.unwrap();
        app.animations
            .tick(&mut app.scene, start + Duration::from_millis(250));
        let quarter = capture(&app);
        let id = app
            .layouts
            .iter()
            .find(|l| l.node != app.core().unwrap().borrow().tree().root())
            .unwrap()
            .node;
        app.core()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_class(id, "hidden")
            .unwrap();
        assert!(app.update_frame());
        let blank = capture(&app);
        let ink = |image: &[u8]| {
            image
                .chunks_exact(4)
                .enumerate()
                .filter(|(_, px)| px[0] < 220)
                .map(|(i, _)| (i % 32, i / 32))
                .collect::<Vec<_>>()
        };
        assert!(ink(&blank).is_empty());
        for frame in [&first, &quarter] {
            let pixels = ink(frame);
            assert!(pixels.len() > 15 && pixels.len() < 100, "{pixels:?}");
            assert!(pixels.iter().all(|&(x, y)| x < 16
                && y < 16
                && (!(6..10).contains(&x) || !(6..10).contains(&y))));
        }
        assert_ne!(ink(&first), ink(&quarter));
    }

    #[cfg(feature = "slug")]
    #[test]
    fn spinner_glyph_is_painted_in_its_box_and_turns_about_the_middle() {
        use crate::types::ActiveTransform;
        use mikui_vector2d_wgpu::PathCommand;

        let spinner = Spinner::new()
            .class("w-6 h-6 text-muted-foreground")
            .icon(glyph("M14 3h5"));
        let core = Mikui::new().child(View::new().class("flex p-2").child(spinner));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let slot = app.animations.slots[0].0;
        let rect = app
            .layouts
            .iter()
            .map(|layout| layout.rect)
            .find(|rect| rect.size == Size::new(24.0, 24.0))
            .unwrap();
        // The ink's ends from the middle of the box, as the transform places them.
        let ends = |scene: &Scene| {
            let mut stack: Vec<ActiveTransform> = Vec::new();
            for primitive in &scene.primitives[..=slot] {
                apply_transform_primitive(primitive, &mut stack);
            }
            let Primitive::VectorPath(placed) = &scene.primitives[slot + 1] else {
                panic!("the glyph's stroke")
            };
            assert_eq!(
                placed.stroke_color,
                WgpuTheme::default().tokens.muted_foreground
            );
            assert!(matches!(
                scene.primitives[slot + 2],
                Primitive::PopTransform
            ));
            let [PathCommand::MoveTo(from), PathCommand::LineTo(to)] = placed.path.commands[..]
            else {
                panic!("one line")
            };
            [from, to].map(|p| {
                let p = placed.path.transform.transform_point(p);
                let at = stack.last().unwrap().affine.apply(Point::new(
                    placed.origin_px[0] + p.x * placed.scale_px_per_unit,
                    placed.origin_px[1] - p.y * placed.scale_px_per_unit,
                ));
                (at.x - rect.center().x, at.y - rect.center().y)
            })
        };
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1) < 0.001;
        let start = app.animations.anchor.unwrap();
        let still = ends(&app.scene);
        assert!(
            near(still[0], (2.0, -9.0)) && near(still[1], (7.0, -9.0)),
            "{still:?}"
        );
        app.animations
            .tick(&mut app.scene, start + Duration::from_millis(125));
        let turned = ends(&app.scene);
        let (sin, cos) = (TAU / 8.0).sin_cos();
        for ((x, y), at) in still.into_iter().zip(turned) {
            assert!(
                near(at, (x * cos - y * sin, x * sin + y * cos)),
                "{turned:?}"
            );
        }
    }

    #[cfg(not(feature = "slug"))]
    #[test]
    fn spinner_without_the_vector_lane_keeps_the_arc() {
        let scene = |spinner: Spinner| {
            let core = Mikui::new().child(spinner);
            let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
            assert!(app.update_frame());
            assert_eq!(app.animations.slots.len(), 1);
            format!("{:?}", app.scene.primitives)
        };
        assert_eq!(
            scene(Spinner::new().icon(glyph("M14 3h5"))),
            scene(Spinner::new())
        );
    }

    /// The mask of `spinner_scroll_mask_inside_the_hole_suspends_until_the_stroke_returns`
    /// lies wholly in the arc's hole.
    #[cfg(feature = "slug")]
    #[test]
    fn spinner_glyph_keeps_the_clock_when_only_its_middle_shows() {
        use mikui_core::components::ScrollArea;
        let core = Mikui::new().child(
            ScrollArea::new().class("w-7 h-7").child(
                View::new()
                    .class("flex flex-col items-center w-6")
                    .child(Spinner::new().class("w-12 h-12").icon(glyph("M11 12h2"))),
            ),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let mut theme = WgpuTheme::default();
        theme.tokens.spacing.radius_card = 14.0;
        theme.tokens.spacing.stroke_width_hairline = 2.0;
        app.set_theme(theme);
        app.set_surface_size(64, 64, 1.0);
        assert!(app.update_frame());
        let area = app.scroll_area_ids()[0];
        assert!(app.scroll_area_by(area, 12.0));
        assert!(app.on_about_to_wait_tick().is_some());
    }

    #[cfg(all(feature = "gpu-tests", feature = "slug"))]
    #[test]
    fn spinner_gpu_glyph_turns() {
        let backends = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
        let gpu = crate::OffscreenRenderer::with_backends(backends, 64, 64).unwrap();
        let core = Mikui::new().child(Spinner::new().class("w-12 h-12").icon(glyph("M12 3v5")));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(64, 64, 1.0);
        assert!(app.update_frame());
        // The middle of the dark pixels, from the middle of the Spinner.
        let ink = |app: &WgpuApp| {
            let image =
                crate::capture_scene_rgba(&gpu, app.scene(), app.text_system.as_ref(), None)
                    .unwrap();
            let dark: Vec<_> = image
                .chunks_exact(4)
                .enumerate()
                .filter(|(_, px)| px[0] < 128)
                .map(|(i, _)| ((i % 64) as f32 - 23.5, (i / 64) as f32 - 23.5))
                .collect();
            assert!(!dark.is_empty());
            let n = dark.len() as f32;
            (
                dark.iter().map(|p| p.0).sum::<f32>() / n,
                dark.iter().map(|p| p.1).sum::<f32>() / n,
            )
        };
        let start = app.animations.anchor.unwrap();
        let still = ink(&app);
        app.animations
            .tick(&mut app.scene, start + Duration::from_millis(125));
        let turned = ink(&app);
        let (sin, cos) = (TAU / 8.0).sin_cos();
        let expected = (still.0 * cos - still.1 * sin, still.0 * sin + still.1 * cos);
        assert!(still.1 < -10.0, "{still:?}");
        assert!(
            (turned.0 - expected.0).hypot(turned.1 - expected.1) < 0.75,
            "{turned:?} {expected:?}"
        );
    }

    #[test]
    fn spinner_scroll_clipping_suspends_and_resumes_frame_demand() {
        let _lock = crate::transitions::tests::preference();
        use mikui_core::components::ScrollArea;
        let core = Mikui::new().child(
            ScrollArea::new().class("h-9").child(
                View::new()
                    .class("flex flex-col")
                    .child(Spinner::new())
                    .child(View::new().class("h-25")),
            ),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let area = app.scroll_area_ids()[0];
        assert!(app.on_about_to_wait_tick().is_some());
        assert!(app.scroll_area_by(area, 60.0));
        assert!(app.on_about_to_wait_tick().is_none());
        assert!(app.scroll_area_by(area, -60.0));
        assert!(app.on_about_to_wait_tick().is_some());
    }

    #[test]
    fn spinner_turns_in_place_and_drops_the_last_deadline() {
        let _lock = crate::transitions::tests::preference();
        let core = Mikui::new().child(
            View::new()
                .class("flex text-muted-foreground")
                .child(Spinner::new())
                .child(Spinner::new().class("w-6 h-6 text-foreground")),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let core = app.core().unwrap().clone();
        let parent = {
            let core = core.borrow();
            let tree = core.tree();
            tree.get(tree.root()).unwrap().children[0]
        };
        let children = core.borrow().tree().get(parent).unwrap().children.clone();
        for theme in [WgpuTheme::dark(), WgpuTheme::light()] {
            app.set_theme(theme);
            app.rebuild_scene_from_tree();
            assert!(app.hit_test_entries().is_empty());
            assert_eq!(app.animations.slots.len(), 2);
            for (i, &color) in [
                theme.tokens.muted_foreground,
                theme.tokens.surface_foreground,
            ]
            .iter()
            .enumerate()
            {
                let id = children[i];
                let rect = app.layouts.iter().find(|l| l.node == id).unwrap().rect;
                assert_eq!(rect.size.width, [16., 24.][i]);
                assert_eq!(rect.size.height, rect.size.width);
                let slot = app.animations.slots[i].0;
                let Primitive::PushTransform(t) = app.scene.primitives[slot] else {
                    panic!()
                };
                assert_eq!(t.pivot, rect.center());
                match &app.scene.primitives[slot + 1] {
                    #[cfg(feature = "slug")]
                    Primitive::VectorPath(path) => assert_eq!(path.stroke_color, color),
                    #[cfg(not(feature = "slug"))]
                    Primitive::Quad(q) => assert_eq!(q.fill, color),
                    _ => panic!("missing arc"),
                }
            }
        }
        assert!(!app.focus_node(children[0]));
        let anchor = app.animations.anchor.unwrap();
        assert!(!app.animations.tick(&mut app.scene, anchor));
        for ms in [250, 500, 1000, 2250] {
            assert!(app
                .animations
                .tick(&mut app.scene, anchor + Duration::from_millis(ms)));
            for &(slot, _) in &app.animations.slots {
                let Primitive::PushTransform(t) = app.scene.primitives[slot] else {
                    panic!()
                };
                assert_eq!(t.rotation, measured(ms));
            }
            assert!(!core.borrow().tree().is_dirty());
        }
        core.borrow_mut()
            .tree_mut()
            .set_class(children[0], "hidden")
            .unwrap();
        assert!(app.update_frame());
        assert_eq!(app.animations.slots.len(), 1);
        assert!(app.on_about_to_wait_tick().is_some());
        app.surface_occluded = true;
        assert!(app.on_about_to_wait_tick().is_none());
        app.surface_occluded = false;
        core.borrow_mut().tree_mut().set_opacity(parent, 0.0);
        assert!(app.update_frame());
        assert!(app.on_about_to_wait_tick().is_none());
        core.borrow_mut().tree_mut().set_opacity(parent, 1.0);
        core.borrow_mut()
            .tree_mut()
            .set_class(parent, "hidden")
            .unwrap();
        assert!(app.update_frame());
        assert!(app.on_about_to_wait_tick().is_none());
        core.borrow_mut()
            .tree_mut()
            .set_class(parent, "flex")
            .unwrap();
        assert!(app.update_frame());
        assert!(app.on_about_to_wait_tick().is_some());
        core.borrow_mut().tree_mut().remove_node(parent);
        assert!(app.update_frame());
        assert!(app.on_about_to_wait_tick().is_none());
        assert!(!app.update_frame());
    }

    mod fade {
        use super::*;
        use crate::types::{linear_to_srgb, srgb_to_linear, Color, Quad};
        use mikui_core::components::{ScrollArea, Skeleton};

        fn app(view: View, theme: WgpuTheme) -> WgpuApp {
            let core = Mikui::new().child(view);
            let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
            app.set_theme(theme);
            app.set_surface_size(640, 480, 1.0);
            assert!(app.update_frame());
            app
        }

        /// Each placeholder's quad with the transform that fades it.
        fn painted(app: &WgpuApp) -> Vec<(Quad, f32)> {
            app.scene
                .primitives
                .windows(2)
                .filter_map(|pair| match pair {
                    [Primitive::PushTransform(t), Primitive::Quad(q)] => Some((*q, t.opacity)),
                    _ => None,
                })
                .collect()
        }

        fn sizes(app: &WgpuApp) -> Vec<(f32, f32)> {
            painted(app)
                .iter()
                .map(|(q, _)| {
                    assert!(
                        app.layouts.iter().any(|l| l.rect == q.rect),
                        "painted {:?} is no node's box",
                        q.rect
                    );
                    (q.rect.size.width.round(), q.rect.size.height)
                })
                .collect()
        }

        fn bar(class: &str) -> Skeleton {
            Skeleton::new().height(16.0).class(class)
        }

        #[test]
        fn the_bar_is_painted_at_the_size_layout_gave_it() {
            let view = View::new()
                .class("flex flex-col w-80 gap-2")
                .child(Skeleton::new().width(96.0).height(16.0))
                .child(Skeleton::new().class("w-10 h-10"));
            assert_eq!(
                sizes(&app(view, WgpuTheme::default())),
                [(96.0, 16.0), (40.0, 40.0)]
            );
        }

        #[test]
        fn bars_follow_width_and_aspect_classes() {
            let view = View::new()
                .class("flex flex-col w-80 gap-2")
                .child(bar("w-full"))
                .child(bar("w-2/3"))
                .child(
                    View::new()
                        .class("flex gap-4")
                        .child(bar("flex-1"))
                        .child(Skeleton::new().width(96.0).height(16.0)),
                )
                .child(Skeleton::new().class("aspect-video w-full"));
            // 208 is what 96 px and a 16 px gap leave of 320 px.
            assert_eq!(
                sizes(&app(view, WgpuTheme::default())),
                [
                    (320.0, 16.0),
                    (213.0, 16.0),
                    (208.0, 16.0),
                    (96.0, 16.0),
                    (320.0, 180.0)
                ]
            );
        }

        #[test]
        fn a_growing_bar_keeps_its_width_in_a_box_sized_by_its_content() {
            let view = View::new()
                .class("flex flex-col w-80 items-center")
                .child(View::new().class("flex flex-col").child(bar("flex-1")));
            let app = app(view, WgpuTheme::default());
            let rect = painted(&app)[0].0.rect;
            // 100 px, centered in 320 px.
            assert_eq!((rect.origin.x, rect.size.width), (110.0, 100.0));
        }

        #[test]
        fn fill_and_radius_come_from_the_reference_and_the_class() {
            for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
                let view = View::new()
                    .class("flex flex-col")
                    .child(Skeleton::new())
                    .child(
                        Skeleton::new()
                            .width(48.0)
                            .height(40.0)
                            .class("rounded-full"),
                    );
                let quads = painted(&app(view, theme));
                let radii: Vec<f32> = quads.iter().map(|(q, _)| q.corner_radii.top_left).collect();
                // The measured 8 px, and half the shorter side.
                assert_eq!(radii, [8.0, 20.0]);
                for (quad, opacity) in quads {
                    assert_eq!(quad.fill, theme.tokens.muted);
                    assert_eq!(opacity, 1.0);
                }
            }
        }

        /// The reference's curve as a fine polyline: no solver.
        fn eased(x: f64) -> f64 {
            let at = |p1: f64, p2: f64, t: f64| {
                let u = 1. - t;
                3. * u * u * t * p1 + 3. * u * t * t * p2 + t * t * t
            };
            let mut before = (0., 0.);
            for step in 1..=100_000 {
                let t = f64::from(step) / 100_000.;
                let point = (at(0.4, 0.6, t), at(0., 1., t));
                if point.0 >= x {
                    let along = (x - before.0) / (point.0 - before.0);
                    return before.1 + (point.1 - before.1) * along;
                }
                before = point;
            }
            1.
        }

        /// CSS opacity at times of the clock: 1 and 0.5 at the ends of each
        /// half of the 2 s cycle.
        const TIMES: [(u64, f64); 6] = [
            (0, 0.),
            (500, 0.5),
            (1000, 1.),
            (1500, 0.5),
            (2000, 0.),
            (300, 0.3),
        ];

        fn css_opacity(halves: f64) -> f64 {
            1. - 0.5 * eased(halves)
        }

        /// What a browser shows: a blend of the encoded values.
        fn browser(fill: Color, backdrop: Color, opacity: f64) -> [f64; 3] {
            [
                (fill.r, backdrop.r),
                (fill.g, backdrop.g),
                (fill.b, backdrop.b),
            ]
            .map(|(f, b)| 255. * (f64::from(b) + f64::from(f - b) * opacity))
        }

        #[test]
        fn the_pulse_shows_the_browsers_colour_at_each_time() {
            let _lock = crate::transitions::tests::preference();
            for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
                let mut app = app(View::new().child(Skeleton::new()), theme);
                let anchor = app.animations.anchor.unwrap();
                let (fill, backdrop) = (theme.tokens.muted, theme.tokens.surface);
                for (millis, halves) in TIMES {
                    app.animations
                        .sample(&mut app.scene, anchor + Duration::from_millis(millis));
                    let alpha = painted(&app)[0].1;
                    let shown = [
                        (fill.r, backdrop.r),
                        (fill.g, backdrop.g),
                        (fill.b, backdrop.b),
                    ]
                    .map(|(f, b)| {
                        let linear = srgb_to_linear(f) * alpha + srgb_to_linear(b) * (1.0 - alpha);
                        f64::from(linear_to_srgb(linear)) * 255.
                    });
                    let expected = browser(fill, backdrop, css_opacity(halves));
                    for (shown, expected) in shown.iter().zip(expected) {
                        assert!(
                            (shown - expected).abs() < 0.6,
                            "{millis} ms: {shown}, a browser shows {expected}"
                        );
                    }
                }
                assert!(!app.core().unwrap().borrow().tree().is_dirty());
            }
        }

        #[cfg(feature = "gpu-tests")]
        #[test]
        fn the_pulse_gpu_pixel_is_the_browsers() {
            let backends = if cfg!(target_os = "macos") {
                wgpu::Backends::METAL
            } else {
                wgpu::Backends::VULKAN
            };
            let gpu = crate::OffscreenRenderer::with_backends(backends, 32, 32).unwrap();
            // The capture stores linear 8-bit colour, whose steps are too wide for
            // the theme's own dark greys. Two of them are under 2 levels here,
            // where a blend in linear light would be 13 levels too light.
            let mut theme = WgpuTheme::dark();
            theme.tokens.surface = Color::rgb(0.35, 0.35, 0.35);
            theme.tokens.muted = Color::rgb(0.8, 0.8, 0.8);
            let core = Mikui::new().child(Skeleton::new().width(32.0).height(32.0));
            let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
            app.set_theme(theme);
            app.set_surface_size(32, 32, 1.0);
            assert!(app.update_frame());
            let anchor = app.animations.anchor.unwrap();
            app.animations
                .tick(&mut app.scene, anchor + Duration::from_millis(1000));
            // What the walk assumes is behind the tree.
            let surface = theme.tokens.surface.with_alpha(1.0);
            // The window's own colour, below the placeholder.
            let mut scene = app.scene().clone();
            scene.primitives.insert(
                0,
                Primitive::Quad(Quad {
                    rect: Rect::new(Point::new(0.0, 0.0), scene.viewport),
                    fill: surface,
                    corner_radii: CornerRadii::all(0.0),
                    stroke: None,
                }),
            );
            let image =
                crate::capture_scene_rgba(&gpu, &scene, app.text_system.as_ref(), None).unwrap();
            let pixel = &image[(16 * 32 + 16) * 4..][..3];
            let expected = browser(theme.tokens.muted, surface, 0.5);
            eprintln!("painted {pixel:?}, a browser shows {expected:?}");
            for (&shown, expected) in pixel.iter().zip(expected) {
                assert!((f64::from(shown) - expected).abs() <= 2.5, "{pixel:?}");
            }
        }

        #[test]
        fn only_a_placeholder_in_view_asks_for_frames() {
            let _lock = crate::transitions::tests::preference();
            let mut hidden = app(
                View::new().child(Skeleton::new().class("hidden")),
                WgpuTheme::default(),
            );
            assert!(hidden.on_about_to_wait_tick().is_none());

            let view = View::new().child(
                ScrollArea::new().class("h-9").child(
                    View::new()
                        .class("flex flex-col")
                        .child(Skeleton::new())
                        .child(View::new().class("h-25")),
                ),
            );
            let mut scrolled = app(view, WgpuTheme::default());
            let area = scrolled.scroll_area_ids()[0];
            assert!(scrolled.on_about_to_wait_tick().is_some());
            assert!(scrolled.scroll_area_by(area, 60.0));
            assert!(scrolled.on_about_to_wait_tick().is_none());
            let later = Instant::now() + FRAME;
            assert!(!scrolled.animations.tick(&mut scrolled.scene, later));
            assert!(scrolled.scroll_area_by(area, -60.0));
            assert!(scrolled.on_about_to_wait_tick().is_some());
        }

        #[test]
        fn a_corner_cut_away_by_a_rounded_clip_asks_for_no_frame() {
            let viewport = Rect::new(Point::new(0.0, 0.0), Size::new(64.0, 64.0));
            let clip = (viewport, Some(CornerRadii::all(32.0)));
            let seen = |x, side| {
                rect_visible(
                    Rect::new(Point::new(x, x), Size::new(side, side)),
                    ActiveTransform::IDENTITY,
                    viewport,
                    &[clip],
                    0.0,
                )
            };
            assert!(!seen(0.0, 8.0));
            assert!(seen(0.0, 16.0));
            assert!(!seen(64.0, 8.0));
        }

        #[test]
        fn a_spinner_and_a_placeholder_share_one_deadline() {
            let _lock = crate::transitions::tests::preference();
            let view = View::new()
                .class("flex")
                .child(Spinner::new())
                .child(Skeleton::new());
            let mut app = app(view, WgpuTheme::default());
            assert_eq!(app.animations.slots.len(), 2);
            let now = app.animations.anchor.unwrap() + Duration::from_millis(500);
            assert!(app.animations.tick(&mut app.scene, now));
            assert_eq!(app.animations.deadline(), Some(now + FRAME));
            // Without vector paths the arc is made of quads too.
            assert!(painted(&app).last().unwrap().1 < 1.0);
            assert!(app
                .scene
                .primitives
                .iter()
                .any(|p| matches!(p, Primitive::PushTransform(t) if t.rotation == measured(500))));
        }
    }
}
