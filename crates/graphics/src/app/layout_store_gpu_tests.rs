//! The picture is the same, pixel for pixel, whether laid out text is kept or
//! laid out each time, and whether the draws a clip hides are left out and
//! equal clip masks shared, or not.

use std::sync::Arc;

use mikui_core::components::{Mikui, ScrollArea, Text, TextField, View};
use mikui_runtime::NodeKind;
use mikui_text::{CompositeTextSystem, LayoutStore};

use super::*;
use crate::types::{Backdrop, Color, CornerRadii, NodeTransform, Point, Primitive, Quad, Rect};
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
    area: mikui_runtime::NodeId,
    /// Text to leave out of the picture, to see that it shows.
    omit: Option<&'static str>,
}

/// Texts of which only a part is in their clip, or in a layer: each must show.
const SHOWN: [&str; 4] = [
    // Its rectangle is below the clip, its ink rises into it.
    "Above its line",
    // Its rectangle starts after the clip ends, its ink starts before.
    "j",
    "in a layer with opacity",
    "half under the backdrop",
];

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
                    .class("h-24 rounded-lg border")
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
        area,
        omit: None,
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
        assert!(
            scene.primitives.iter().any(|primitive| matches!(
                primitive,
                Primitive::PushClipRounded(_, radii) if radii.top_left > 0.0
            )),
            "the scrolled area has a rounded edge"
        );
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

        // Lines a pixel high leave their ink far above their rectangle.
        let tight = |x: f32, y: f32, size: f32, content: &str| {
            let mut primitive = at(x, y, 200.0, content);
            if let Primitive::Text(text) = &mut primitive {
                text.style.font_size_px = size;
                text.style.line_height_px = 1.0;
            }
            primitive
        };
        let quad = |x: f32, y: f32, width: f32, height: f32| Quad {
            rect: Rect::new(Point::new(x, y), Size::new(width, height)),
            fill: Color::rgba(0.2, 0.5, 0.9, 1.0),
            corner_radii: CornerRadii::all(3.0),
            stroke: None,
        };
        scene.push_clip(Rect::new(Point::new(300.0, 480.0), Size::new(200.0, 40.0)));
        scene.push(tight(300.0, 523.0, 40.0, SHOWN[0]));
        scene.pop_clip();
        // The hook of a `j` reaches left of where its line starts.
        scene.push_clip(Rect::new(Point::new(200.0, 300.0), Size::new(27.0, 200.0)));
        scene.push(tight(230.0, 400.0, 160.0, SHOWN[1]));
        scene.pop_clip();

        // Nothing of these is in their clip, or in the target.
        scene.push(at(20.0, 2000.0, 200.0, "far below the window"));
        scene.quad(quad(-90.0, 20.0, 40.0, 40.0));
        scene.push_clip(Rect::new(Point::new(480.0, 560.0), Size::new(30.0, 40.0)));
        scene.push(at(20.0, 575.0, 100.0, "outside its clip"));
        scene.quad(quad(20.0, 600.0, 40.0, 10.0));
        // This one is, once it is scaled.
        scene.push_transform(NodeTransform {
            pivot: Point::new(450.0, 580.0),
            rotation: 0.0,
            scale: 3.0,
            opacity: 1.0,
        });
        scene.quad(quad(462.0, 575.0, 8.0, 8.0));
        scene.pop_transform();
        scene.pop_clip();

        // More glyphs than one shared buffer holds.
        for line in 0..40 {
            let y = 4.0 + 15.0 * line as f32;
            scene.push(at(
                260.0,
                y,
                250.0,
                "many small glyphs in one buffer, then more",
            ));
        }

        // Two clips that are equal, and one that is not.
        for (y, radius) in [(600.0, 8.0), (600.0, 8.0), (618.0, 5.0)] {
            let rect = Rect::new(Point::new(300.0, y), Size::new(120.0, 16.0));
            scene.push_clip_rounded(rect, CornerRadii::all(radius));
            scene.quad(quad(300.0, y, 30.0, 16.0));
            scene.push(at(304.0, y, 200.0, "rounded and cut"));
            scene.pop_clip();
        }

        let layer = Rect::new(Point::new(10.0, 500.0), Size::new(220.0, 24.0));
        scene.push_layer_with_opacity(layer, 0.5);
        scene.push(at(12.0, 502.0, 200.0, SHOWN[2]));
        scene.pop_layer();
        // A layer with all of its draws left out still starts empty.
        scene.push_layer_with_opacity(layer, 0.5);
        scene.push(at(20.0, 2000.0, 200.0, "far below the window"));
        scene.pop_layer();

        scene.push_clip(Rect::new(Point::new(80.0, 620.0), Size::new(200.0, 8.0)));
        scene.push(at(84.0, 616.0, 190.0, SHOWN[3]));
        scene.pop_clip();
        scene.backdrop(Backdrop {
            rect: Rect::new(Point::new(120.0, 612.0), Size::new(60.0, 24.0)),
            corner_radii: CornerRadii::all(6.0),
            blur_radius: 2.0,
            tint: Color::rgba(0.9, 1.0, 0.9, 0.3),
        });
        if let Some(omit) = self.omit {
            scene.primitives.retain(
                |primitive| !matches!(primitive, Primitive::Text(text) if text.content == omit),
            );
        }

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

/// The box a hidden text was judged by may be of another colour, and so of
/// another weight.
#[cfg(feature = "slug")]
#[test]
fn hidden_text_stays_unexpanded_with_the_weight() {
    let mut scene = scene();
    let mut frame = DebugFrame::new(WIDTH, HEIGHT).expect("these tests need a GPU");
    let plain = scene.picture(&mut frame);
    frame.switches().weigh_text = true;
    let heavy = scene.picture(&mut frame);
    assert!(heavy != plain, "the weight shows");
    assert!(frame.switches().unexpanded >= 8);
    // Other colours, with the boxes of the ones before.
    scene.app.toggle_theme();
    for offset in [10.0, 130.0] {
        scene.app.scroll_offsets.insert(scene.area, offset);
        let short = scene.picture(&mut frame);
        assert!(frame.switches().unexpanded >= 8);
        frame.switches().keep_hidden = true;
        assert!(scene.picture(&mut frame) == short, "at {offset}");
        frame.switches().keep_hidden = false;
    }
}

#[test]
fn left_out_draws_and_shared_masks_give_the_same_picture() {
    let mut scene = scene();
    // Focus asks for a walked tree.
    scene.picture(&mut DebugFrame::new(WIDTH, HEIGHT).expect("these tests need a GPU"));
    scene.select();
    scene.compose();
    // Scales of 1, 1.25 and 2.
    for scale in [1.0, 1.25, 2.0] {
        let [width, height] = [WIDTH, HEIGHT].map(|side| (side as f32 * scale) as u32);
        let mut frame = DebugFrame::new(width, height).expect("these tests need a GPU");
        // Twice: a text is left unexpanded by what it drew before.
        let first = scene.picture(&mut frame);
        let short = scene.picture(&mut frame);
        assert!(first == short, "expanded once or left out, at {scale}");
        let switches = frame.switches();
        let (skipped, unexpanded, masks) = (switches.skipped, switches.unexpanded, switches.masks);
        // What is put outside above, and the rows below the scrolled area.
        assert!(skipped >= 2, "left out: {skipped}");
        assert!(unexpanded >= 8, "not expanded: {unexpanded}");

        // Rows that were hidden scroll into view, and others out of it.
        scene.app.scroll_offsets.insert(scene.area, 130.0);
        let scrolled = scene.picture(&mut frame);
        assert!(scrolled != short, "scrolled at {scale}");
        frame.switches().keep_hidden = true;
        assert!(
            scene.picture(&mut frame) == scrolled,
            "nothing left out once scrolled, at {scale}"
        );
        frame.switches().keep_hidden = false;
        scene.app.scroll_offsets.insert(scene.area, 10.0);
        scene.picture(&mut frame);
        assert!(
            scene.picture(&mut frame) == short,
            "scrolled back at {scale}"
        );

        frame.switches().keep_hidden = true;
        assert!(
            scene.picture(&mut frame) == short,
            "nothing left out, at {scale}"
        );
        assert_eq!(frame.switches().skipped, 0);
        assert_eq!(frame.switches().unexpanded, 0);

        frame.switches().mask_per_draw = true;
        assert!(
            scene.picture(&mut frame) == short,
            "nor any mask shared, at {scale}"
        );
        assert!(
            masks < frame.switches().masks,
            "shared: {masks} of {}",
            frame.switches().masks
        );

        frame.switches().glyphs_per_draw = true;
        assert!(
            scene.picture(&mut frame) == short,
            "nor any glyph buffer shared, at {scale}"
        );
        frame.switches().glyphs_per_draw = false;

        for text in SHOWN {
            scene.omit = Some(text);
            assert!(
                scene.picture(&mut frame) != short,
                "{text} shows at {scale}"
            );
            scene.omit = None;
        }
    }
}

/// What a text drew while it was transparent must not hide it once it is not:
/// the box of a missing character is triangles, and a transparent one has none.
#[test]
fn a_text_that_fades_in_shows_all_of_its_characters() {
    let mut from = scene();
    from.app.rebuild_scene_from_tree();
    let mut text = from
        .app
        .scene
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            Primitive::Text(text) => Some(text.clone()),
            _ => None,
        })
        .expect("the walk paints text");
    // An outline, then a character that no font has.
    text.content = "W\u{10fffd}".into();
    text.rect = Rect::new(Point::new(100.0, 100.0), Size::new(200.0, 48.0));
    text.style.font_size_px = 40.0;
    text.style.line_height_px = 48.0;
    let mut frame = DebugFrame::new(WIDTH, HEIGHT).expect("these tests need a GPU");
    let mut draw = |alpha: f32, keep_hidden: bool| {
        text.style.color.a = alpha;
        let mut scene = crate::types::Scene::new(Size::new(WIDTH as f32, HEIGHT as f32));
        // Only the second character is in the clip.
        scene.push_clip(Rect::new(Point::new(145.0, 90.0), Size::new(60.0, 70.0)));
        scene.push(Primitive::Text(text.clone()));
        scene.pop_clip();
        frame.switches().keep_hidden = keep_hidden;
        frame.picture(&scene, from.system.as_ref(), from.ids)
    };
    let nothing = draw(0.0, true);
    let whole = draw(1.0, true);
    assert!(whole != nothing, "the character shows");
    assert!(draw(0.0, false) == nothing);
    assert!(
        draw(1.0, false) == whole,
        "it shows after it was transparent"
    );
}
