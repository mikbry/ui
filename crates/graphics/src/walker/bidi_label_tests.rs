//! Labels whose line holds a run for each of its faces.

use std::collections::HashMap;
use std::sync::Arc;

use mikui_core::components::{alert_dialog, AlertDialog, AlertDialogSize, Mikui as CoreMikui};
use mikui_text::{CompositeTextSystem, FontId, HintingMode};
use mikui_vector::{SlugBlobCache, SlugConfig};

use super::*;

const WIDE: f32 = 800.0;

/// Lato, with Amiri behind it for shaped labels.
fn system() -> (CompositeTextSystem, FontId) {
    let mut system = CompositeTextSystem::new();
    let lato = system
        .register_sfnt_face(
            Arc::from(&include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf")[..]),
            0,
        )
        .unwrap();
    let amiri = system
        .register_sfnt_face(
            Arc::from(&include_bytes!("../../../text/tests/fixtures/amiri/Amiri-Regular.ttf")[..]),
            0,
        )
        .unwrap();
    system.set_fallback_chain(lato, &[amiri]).unwrap();
    system.enable_bidi_labels();
    (system, lato)
}

/// An open alert dialog with a link in its description: what is painted and
/// the link's underlines.
fn dialog(
    before: &'static str,
    label: &'static str,
    after: &'static str,
) -> (crate::Scene, Vec<crate::types::Quad>) {
    let (text_system, lato) = system();
    let mut core = CoreMikui::new().child(
        AlertDialog::new("Delete chat")
            .size(AlertDialogSize::Sm)
            .title("Delete chat?")
            .description_link(before, label, "#", after),
    );
    let trigger = core
        .tree()
        .nodes()
        .find_map(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. }
                if type_name == "alert_dialog_trigger")
            .then_some(node.id)
        })
        .unwrap();
    assert!(alert_dialog::open_alert_dialog(core.tree_mut(), trigger));
    let theme = WgpuTheme::default();
    let line_color = theme.tokens.muted_foreground;
    let options = WalkOptions {
        viewport: Size::new(WIDE, 600.0),
        theme,
        text_system: &text_system,
        slug_font_id: Some(lato),
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &HashMap::new(),
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: BlendSpace::Linear,
    };
    let registry = WgpuRendererRegistry::with_defaults();
    let painted = walk_app_tree(core.tree(), &registry, &options).unwrap();
    let lines = painted
        .scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Quad(quad) if quad.fill == line_color && quad.rect.size.height == 1.0 => {
                Some(*quad)
            }
            _ => None,
        })
        .collect();
    (painted.scene, lines)
}

fn underlines(before: &'static str, label: &'static str, after: &'static str) -> usize {
    dialog(before, label, after).1.len()
}

/// The line stands two pixels under the row the description's glyphs stand on.
#[test]
fn a_link_underline_keeps_its_distance_from_the_painted_glyphs() {
    let (scene, lines) = dialog("View ", "Settings", " now.");
    let description = scene
        .primitives
        .iter()
        .find(|p| matches!(p, Primitive::Text(text) if text.content == "View Settings now."))
        .expect("the description");
    let (system, lato) = system();
    let glyph = crate::slug_text::expand_slug_text(
        std::slice::from_ref(description),
        Some(lato),
        None,
        None,
        HintingMode::None,
        1.0,
        &system,
        &mut SlugBlobCache::new(SlugConfig::new(16, 16, 1)),
    )
    .into_iter()
    .find_map(|p| match p {
        Primitive::SlugGlyph(glyph) => Some(glyph.origin_px[1]),
        _ => None,
    })
    .expect("a glyph");
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].rect.origin.y, glyph.round() + 2.0);
}

#[test]
fn a_link_of_two_faces_has_one_underline() {
    assert_eq!(underlines("View ", "in سلام", " now."), 1);
}

/// The Arabic word after the link is painted between the link's two words.
#[test]
fn a_link_that_bidi_order_splits_is_not_underlined_across_the_gap() {
    assert_eq!(underlines("View ", "in سلام", " مرحبا now."), 2);
}

/// Each of a line's runs ends where rounding puts it, and a sum past the box
/// sends the whole label to the bitmap font.
#[test]
fn end_aligned_mixed_labels_stay_outlines_at_fractional_widths() {
    let (system, lato) = system();
    let content = "min سلام 12 (عرب) min";
    let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
    let intrinsic = system
        .layout(
            content,
            &LayoutSpec {
                font_id: lato,
                font_size_px: 14.0,
                line_height_px: 20.0,
                ..LayoutSpec::default()
            },
            None,
        )
        .iter()
        .flat_map(|run| {
            run.glyphs
                .iter()
                .map(move |g| run.origin_x_px + g.x_px + g.x_advance_px)
        })
        .fold(0.0_f32, f32::max);
    for step in 0..2000 {
        let width = intrinsic + step as f32 * 0.137;
        let style = TextStyle {
            base_direction: Default::default(),
            font: crate::types::FontFaceId(0),
            font_size_px: 14.0,
            line_height_px: 20.0,
            color: Color::rgb(0.0, 0.0, 0.0),
            align: crate::types::TextAlign::End,
            weight: FontWeight::Regular,
        };
        let text = Primitive::Text(Text {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(width, 20.0)),
            content: content.into(),
            style,
        });
        let primitives = crate::slug_text::expand_slug_text(
            &[text],
            Some(lato),
            None,
            None,
            HintingMode::None,
            1.0,
            &system,
            &mut cache,
        );
        // An inkless space is a blank bitmap stand-in in every outline label.
        assert!(
            primitives.iter().all(|p| match p {
                Primitive::Text(text) => text.content == " ",
                p => matches!(p, Primitive::SlugGlyph(_)),
            }),
            "width {width}"
        );
    }
}
