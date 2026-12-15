//! One clock per scene, driven by the existing winit deadline or host frame.
//! Updating the retained transforms avoids relayout or a tree mutation per turn.
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use mikui_core::components::Spinner;
use mikui_runtime::animation::{advance, reduced_motion};

use crate::components::spinner::swept_radii;
use crate::render::{apply_transform_primitive, transform_clip_radii, transform_clip_rect};
use crate::tessellation::clamp_corner_radii;
use crate::types::{ActiveTransform, CornerRadii, Point, Primitive, Rect, Scene, Size};

const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);

#[derive(Default)]
pub(super) struct Spinners {
    slots: Vec<usize>,
    anchor: Option<Instant>,
    next: Option<Instant>,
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
    unit: f32,
    active: ActiveTransform,
    viewport: Rect,
    clips: &[(Rect, Option<CornerRadii>)],
    pixel: f32,
) -> bool {
    let center = active.affine.apply(pivot);
    let (inner, outer) = swept_radii(unit * active.affine.a.hypot(active.affine.b));
    if active.opacity <= 0.0 || outer <= 0.0 {
        return false;
    }
    let scissor = clips
        .iter()
        .fold(viewport, |area, (rect, _)| area.intersect(*rect));
    if scissor.size.width <= 0.0 || scissor.size.height <= 0.0 {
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
    // GPU scissors round outwards, admitting pixel centers up to half
    // a pixel beyond the logical clip. The viewport itself is hard.
    let bounds = Rect::new(center, Size::new(0.0, 0.0)).expand(sweep.outer);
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

impl Spinners {
    pub(super) fn mount(
        &mut self,
        slots: Vec<(usize, f32)>,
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
        for (slot, unit) in slots {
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
                if visible(t.pivot, unit, active, viewport, &clips, pixel) {
                    self.slots.push(slot);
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
        self.next
    }

    pub(super) fn tick(&mut self, scene: &mut Scene, now: Instant) -> bool {
        if self.slots.is_empty() {
            return false;
        }
        // A live preference change must paint the neutral frame once,
        // even if the previous frame's deadline hasn't arrived.
        let due = self.next.is_some_and(|at| now >= at);
        if !due && self.next.is_none() == reduced_motion() {
            return false;
        }
        self.sample(scene, now);
        true
    }

    fn sample(&mut self, scene: &mut Scene, now: Instant) {
        let start = *self.anchor.get_or_insert(now);
        let (turn, done) = advance(now.saturating_duration_since(start), &Spinner::animation());
        self.next = (!done).then_some(now + FRAME);
        for &slot in &self.slots {
            if let Some(Primitive::PushTransform(transform)) = scene.primitives.get_mut(slot) {
                transform.rotation = turn * TAU;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{WgpuApp, WgpuRendererRegistry, WgpuTheme};
    use mikui_core::components::{Mikui, View};

    #[test]
    fn spinner_frame_demand_follows_scaled_paint_bounds() {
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
            assert_eq!(app.spinners.deadline().is_some(), visible, "scale {scale}");
            let later = Instant::now() + FRAME;
            assert_eq!(
                app.spinners.tick(&mut app.scene, later),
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
                1.0,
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
                app.spinners.tick(&mut app.scene, Instant::now() + FRAME),
                visible
            );
        }
    }

    #[test]
    fn spinner_sleeps_inside_the_intersection_of_two_scroll_masks() {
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
                app.spinners.tick(&mut app.scene, Instant::now() + FRAME),
                visible
            );
        }
    }

    #[test]
    fn spinner_sleeps_when_the_viewport_only_admits_a_cap_inside_the_hole() {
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
            assert_eq!(app.spinners.deadline().is_some(), visible);
        }
    }

    #[test]
    fn spinner_hole_respects_individual_and_nested_rounded_corners() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(24.0, 24.0));
        let reaches =
            |center, clips: &[_]| visible(center, 2.0, ActiveTransform::IDENTITY, rect, clips, 0.0);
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
        let mut spinners = Spinners::default();
        for (pixel, expected) in [(1.0, true), (0.125, false)] {
            spinners.mount(vec![(slot, 1.0)], &mut scene, pixel, Instant::now());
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
            slots.push((slot, 0.1));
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

        let mut spinners = Spinners::default();
        spinners.mount(slots, &mut scene, 0.0, Instant::now());
        assert_eq!(
            spinners.slots,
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
        let start = app.spinners.anchor.unwrap();
        app.spinners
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

    #[test]
    fn spinner_scroll_clipping_suspends_and_resumes_frame_demand() {
        use mikui_core::components::{ScrollArea, Skeleton};
        let core = Mikui::new().child(
            ScrollArea::new().class("h-9").child(
                View::new()
                    .class("flex flex-col")
                    .child(Spinner::new())
                    .child(Skeleton::new().height(100.0)),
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
            assert_eq!(app.spinners.slots.len(), 2);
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
                let slot = app.spinners.slots[i];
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
        let anchor = app.spinners.anchor.unwrap();
        assert!(!app.spinners.tick(&mut app.scene, anchor));
        for (ms, turn) in [(250, 0.25), (500, 0.5), (1000, 0.0), (2250, 0.25)] {
            assert!(app
                .spinners
                .tick(&mut app.scene, anchor + Duration::from_millis(ms)));
            for &slot in &app.spinners.slots {
                let Primitive::PushTransform(t) = app.scene.primitives[slot] else {
                    panic!()
                };
                assert_eq!(t.rotation, turn * TAU);
            }
            assert!(!core.borrow().tree().is_dirty());
        }
        core.borrow_mut()
            .tree_mut()
            .set_class(children[0], "hidden")
            .unwrap();
        assert!(app.update_frame());
        assert_eq!(app.spinners.slots.len(), 1);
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
}
