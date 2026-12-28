//! The picture is the same, pixel for pixel, whether laid out text is kept or
//! laid out each time.

use std::sync::Arc;

use mikui_core::components::{Mikui, ScrollArea, Text, TextField, View};
use mikui_runtime::NodeKind;
use mikui_text::{CompositeTextSystem, LayoutStore};

use super::*;
use crate::types::{Backdrop, CornerRadii, NodeTransform, Point, Primitive, Rect};
use crate::DebugFrame;

/// Logical pixels. The width is a multiple of 64, as the readback asks.
const WIDTH: u32 = 512;
const HEIGHT: u32 = 640;

struct Scene {
    app: WgpuApp,
    system: Arc<CompositeTextSystem>,
    ids: [FontId; 3],
    selected: mikui_runtime::NodeId,
    composed: mikui_runtime::NodeId,
}

fn scene() -> Scene {
    let fonts = crate::default_fonts();
    let ids = [fonts.regular, fonts.bold, fonts.medium];
    let system = Arc::new(fonts.text_system);
    let rows = (0..12).fold(View::new(), |rows, row| {
        rows.child(Text::new(format!("Scrolled row {row}")))
    });
    let core = Mikui::new().child(
        View::new()
            .class("gap-2 p-4")
            .child(Text::new("Left to right: AVATAR Wave fjord, gypsy quay"))
            .child(Text::new("שלום עולם"))
            .child(Text::new("mixed: abc אבג 123 مرحبا def"))
            .child(View::new().class("w-40").child(Text::new(
                "A sentence long enough to wrap onto several lines of a narrow box",
            )))
            .child(TextField::new("selected text"))
            .child(TextField::new("composing "))
            .child(
                ScrollArea::new()
                    .class("h-24 rounded-xl border")
                    .child(rows),
            ),
    );
    let mut app = WgpuApp::with_app_tree_and_text_system(
        core,
        WgpuRendererRegistry::with_defaults(),
        system.clone(),
    );
    let [regular, bold, medium] = ids.map(Some);
    app.set_slug_font_id(regular);
    app.set_slug_font_id_bold(bold);
    app.set_slug_font_id_medium(medium);
    app.set_surface_size(WIDTH, HEIGHT, 1.0);
    let (fields, area) = {
        let core = app.core().unwrap().borrow();
        let tree = core.tree();
        let fields: Vec<_> = tree
            .nodes()
            .filter(|node| matches!(node.kind, NodeKind::TextField(_)))
            .map(|node| node.id)
            .collect();
        let area = tree
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::ScrollArea(_)))
            .unwrap()
            .id;
        (fields, area)
    };
    // Half a row is above the rounded edge.
    app.scroll_offsets.insert(area, 10.0);
    Scene {
        app,
        system,
        ids,
        selected: fields[0],
        composed: fields[1],
    }
}

impl Scene {
    fn store(&self) -> &LayoutStore {
        self.system.layout_store().unwrap()
    }

    fn select(&mut self) {
        assert!(self.app.focus_node(self.selected));
        assert!(self.app.select_all_text_field());
    }

    fn compose(&mut self) {
        assert!(self.app.focus_node(self.composed));
        self.app.ime_target = Some(self.composed);
        self.app.apply_text_field_ime(Ime::Enabled);
        assert!(self
            .app
            .apply_text_field_ime(Ime::Preedit("かな kana".into(), None)));
    }

    /// Walk, add what no component here makes, and draw into `frame`, whose
    /// size sets the scale.
    fn picture(&mut self, frame: &mut DebugFrame) -> Vec<u8> {
        self.app.walk_cache.flush();
        self.app.rebuild_scene_from_tree();
        let mut scene = self.app.scene.clone();
        let text = scene
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                Primitive::Text(text) => Some(text.clone()),
                _ => None,
            })
            .expect("the walk paints text");
        let at = |x: f32, y: f32, width: f32, content: &str| {
            let mut text = text.clone();
            text.rect = Rect::new(Point::new(x, y), Size::new(width, 20.0));
            text.content = content.into();
            Primitive::Text(text)
        };
        scene.push_transform(NodeTransform {
            pivot: Point::new(360.0, 420.0),
            rotation: 0.4,
            scale: 1.3,
            opacity: 0.8,
        });
        scene.push(at(300.0, 410.0, 200.0, "turned and scaled"));
        scene.pop_transform();
        scene.push(at(300.0, 480.0, 4.0, "W"));
        scene.push(at(20.0, 560.0, 300.0, "Under a blurred backdrop"));
        scene.backdrop(Backdrop {
            rect: Rect::new(Point::new(80.0, 550.0), Size::new(160.0, 50.0)),
            corner_radii: CornerRadii::all(12.0),
            blur_radius: 3.0,
            tint: crate::types::Color::rgba(0.9, 0.9, 1.0, 0.3),
        });
        scene.push(at(100.0, 566.0, 140.0, "over it"));

        scene.viewport = Size::new(WIDTH as f32, HEIGHT as f32);
        let _text = self.app.text_draw_scope();
        frame.picture(&scene, self.system.as_ref(), self.ids)
    }

    /// The picture laid out each time, checked against the one from the store.
    fn compare(&mut self, frame: &mut DebugFrame, what: &str) -> Vec<u8> {
        self.store().set_enabled(false);
        let fresh = self.picture(frame);
        self.store().set_enabled(true);
        self.picture(frame);
        self.store().count_layouts();
        let kept = self.picture(frame);
        assert_eq!(self.store().counted(), (0, 0), "{what}: all from the store");
        assert!(kept == fresh, "{what}");
        kept
    }
}

#[test]
fn kept_text_gives_the_same_picture() {
    let mut scene = scene();
    let mut once = DebugFrame::new(WIDTH, HEIGHT).expect("these tests need a GPU");
    let mut twice = DebugFrame::new(2 * WIDTH, 2 * HEIGHT).expect("these tests need a GPU");

    let plain = scene.compare(&mut once, "plain");
    assert!(
        plain.chunks_exact(4).any(|pixel| pixel != &plain[..4]),
        "something is drawn"
    );
    scene.select();
    let selected = scene.compare(&mut once, "selected");
    assert!(selected != plain, "the selection shows");
    scene.compose();
    let composing = scene.compare(&mut once, "composing");
    assert!(composing != selected, "the composition shows");

    // What was laid out at one scale is drawn at another.
    scene.picture(&mut once);
    scene.store().count_layouts();
    let moved = scene.picture(&mut twice);
    assert_eq!(scene.store().counted(), (0, 0), "the scale is not laid out");
    scene.store().set_enabled(false);
    assert!(
        moved == scene.picture(&mut twice),
        "after a change of scale"
    );
}
