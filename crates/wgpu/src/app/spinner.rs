//! One clock per scene, driven by the existing winit deadline or host frame.
//! Updating the retained transforms avoids relayout or a tree mutation per turn.
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use mikui_core::components::Spinner;
use mikui_runtime::animation::{advance, reduced_motion};

use crate::types::{Primitive, Scene};

const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);

#[derive(Default)]
pub(super) struct Spinners {
    slots: Vec<usize>,
    anchor: Option<Instant>,
    next: Option<Instant>,
}

impl Spinners {
    pub(super) fn mount(&mut self, slots: Vec<usize>, scene: &mut Scene, now: Instant) {
        if slots.is_empty() {
            *self = Self::default();
            return;
        }
        self.slots = slots;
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
