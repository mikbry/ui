//! One clock per scene, driven by the existing winit deadline or host frame.
//! Updating the retained transforms avoids relayout or a tree mutation per turn.
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use mikui_core::components::Spinner;
use mikui_runtime::animation::{advance, reduced_motion};

use crate::components::spinner::swept_radii;
use crate::render::{apply_transform_primitive, transform_clip_radii, transform_clip_rect};
use crate::tessellation::clamp_corner_radii;
use crate::types::{
    rect_contains_rounded, ActiveTransform, CornerRadii, Point, Primitive, Rect, Scene, Size,
};

const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);

#[derive(Default)]
pub(super) struct Spinners {
    slots: Vec<usize>,
    anchor: Option<Instant>,
    next: Option<Instant>,
}

// Bound the distance from the Spinner center in each of its four quadrants.
// Looking toward one corner, the mask can extend beyond the corner's arc
// center by a vector of length at most r (count only outward components).
// The triangle inequality then covers the whole arc, including extrema
// between its endpoints. At r = 0 this is just the rectangular corner.
fn quadrant_bounds(center: Point, rect: Rect, radii: CornerRadii) -> [f32; 4] {
    let left = center.x - rect.origin.x;
    let right = rect.width_end() - center.x;
    let top = center.y - rect.origin.y;
    let bottom = rect.height_end() - center.y;
    [
        (left, top, radii.top_left),
        (right, top, radii.top_right),
        (right, bottom, radii.bottom_right),
        (left, bottom, radii.bottom_left),
    ]
    .map(|(x, y, r)| (x - r).max(0.0).hypot((y - r).max(0.0)) + r)
}

// Node transforms rotate and uniformly scale the entire swept ring.
fn visible(
    pivot: Point,
    unit: f32,
    active: ActiveTransform,
    viewport: Rect,
    clips: &[(Rect, Option<CornerRadii>)],
) -> bool {
    let center = active.affine.apply(pivot);
    let (inner, outer) = swept_radii(unit * active.affine.a.hypot(active.affine.b));
    if active.opacity <= 0.0 || outer <= 0.0 {
        return false;
    }
    let bounds = Rect::new(center, Size::new(0.0, 0.0)).expand(outer);
    let overlap = clips
        .iter()
        .fold(bounds.intersect(viewport), |area, (rect, _)| {
            area.intersect(*rect)
        });
    if overlap.size.width <= 0.0 || overlap.size.height <= 0.0 {
        return false;
    }
    // The nearest point of the common clip must reach the outer edge.
    let dx = (overlap.center().x - center.x).abs();
    let dy = (overlap.center().y - center.y).abs();
    let half_w = overlap.size.width * 0.5;
    let half_h = overlap.size.height * 0.5;
    if (dx - half_w).max(0.0).hypot((dy - half_h).max(0.0)) >= outer {
        return false;
    }

    // At least one quadrant must escape the hole through every clip.
    // Keep each mask's arc centers relative to its original rectangle.
    let mut farthest = quadrant_bounds(center, overlap, CornerRadii::all(0.0));
    for &(rect, radii) in clips {
        let Some(radii) = radii else { continue };
        let radii = clamp_corner_radii(rect, radii);
        for (bound, distance) in farthest
            .iter_mut()
            .zip(quadrant_bounds(center, rect, radii))
        {
            *bound = bound.min(distance);
        }
        // Expanding a rounded mask by the outer radius keeps its corner
        // centers fixed. A square corner alone cannot reach through it.
        let expanded = CornerRadii {
            top_left: radii.top_left + outer,
            top_right: radii.top_right + outer,
            bottom_left: radii.bottom_left + outer,
            bottom_right: radii.bottom_right + outer,
        };
        // The surviving rectangle must also reach inside this mask.
        let nearest = Point::new(
            rect.center().x.clamp(overlap.origin.x, overlap.width_end()),
            rect.center()
                .y
                .clamp(overlap.origin.y, overlap.height_end()),
        );
        if !rect_contains_rounded(rect.expand(outer), expanded, center)
            || !rect_contains_rounded(rect, radii, nearest)
        {
            return false;
        }
    }
    farthest.into_iter().any(|distance| distance > inner)
}

impl Spinners {
    pub(super) fn mount(&mut self, slots: Vec<(usize, f32)>, scene: &mut Scene, now: Instant) {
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
                        clips.push((
                            transform_clip_rect(*rect, transforms.last()),
                            Some(transform_clip_radii(*radii, transforms.last())),
                        ));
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
                if visible(t.pivot, unit, active, viewport, &clips) {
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
    fn spinner_hole_respects_individual_and_nested_rounded_corners() {
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(24.0, 24.0));
        let reaches =
            |center, clips: &[_]| visible(center, 2.0, ActiveTransform::IDENTITY, rect, clips);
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
        spinners.mount(slots, &mut scene, Instant::now());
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
