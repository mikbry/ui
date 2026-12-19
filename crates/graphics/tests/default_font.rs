//! #1197: a default application starts on the embedded Lato face (Slug lane)
//! and the bitmap face stays available as an explicit choice.
#![cfg(all(feature = "slug", native_shell))]

use mikui_core::components::{Label, Mikui as CoreMikui, View};
use mikui_graphics::default_fonts::{lato_bold_bytes, lato_medium_bytes, lato_regular_bytes};
use mikui_graphics::{default_fonts, FontId, Mikui, Primitive, WgpuApp};
use mikui_text::{SfntFace, TextRenderClass};
use std::sync::Arc;

fn label_widths(app: &mut WgpuApp) -> Vec<f32> {
    app.set_surface_size(640, 360, 1.0);
    assert!(app.update_frame());
    app.scene()
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Text(text) if text.content == "Hamburgefonstiv" => {
                Some(text.rect.size.width)
            }
            _ => None,
        })
        .collect()
}

fn app(mikui: Mikui) -> WgpuApp {
    mikui.into_app()
}

fn core() -> CoreMikui {
    CoreMikui::new().child(
        View::new()
            .class("flex")
            .child(Label::new("Hamburgefonstiv")),
    )
}

#[test]
fn default_application_reports_a_non_bitmap_text_system() {
    let mut default = app(Mikui::from_core(core()).unwrap());
    let regular = default.slug_font_id().expect("default regular id");
    let bold = default.slug_font_id_bold().expect("default bold id");
    let medium = default.slug_font_id_medium().expect("default medium id");
    assert_ne!(regular, FontId::BITMAP);
    assert!(regular != bold && regular != medium && bold != medium);
    let system = default.text_system();
    for id in [regular, bold, medium] {
        // Slug-class faces are SFNT-backed; the bitmap face has no SFNT data.
        assert!(system.sfnt_face(id).is_some(), "{id:?} is not an SFNT face");
    }
    assert!(system.sfnt_face(FontId::BITMAP).is_none());
    // The weights are the three distinct Lato faces.
    let weights = [regular, medium, bold].map(|id| system.sfnt_face(id).unwrap().weight_class());
    assert_eq!(weights, [400, 500, 700]);

    // What layout actually uses: the label is measured on Lato, not on the
    // 5x7 bitmap face, so its width differs from the explicit bitmap choice.
    let lato = label_widths(&mut default);
    let mut bitmap = app(Mikui::from_core(core()).unwrap().with_bitmap_text());
    assert_eq!(bitmap.slug_font_id(), None);
    assert_eq!(bitmap.slug_font_id_bold(), None);
    assert_eq!(bitmap.slug_font_id_medium(), None);
    assert!(bitmap.text_system().sfnt_face(regular).is_none());
    let bitmap = label_widths(&mut bitmap);
    assert!(!lato.is_empty() && !bitmap.is_empty());
    assert_ne!(lato, bitmap, "default layout must not use the bitmap face");
}

#[test]
fn default_fonts_registers_three_slug_faces() {
    let fonts = default_fonts();
    for id in [fonts.regular, fonts.medium, fonts.bold] {
        assert_eq!(
            fonts.text_system.render_class(id),
            Some(TextRenderClass::Slug)
        );
    }
    assert_eq!(
        fonts.text_system.render_class(FontId::BITMAP),
        Some(TextRenderClass::Bitmap)
    );
    // The helper pairs with the declarative builder.
    Mikui::new()
        .unwrap()
        .with_slug_font_weights(
            fonts.text_system,
            fonts.regular,
            Some(fonts.bold),
            Some(fonts.medium),
        )
        .unwrap();
}

#[test]
fn set_text_system_resets_the_slug_ids_of_a_replaced_system() {
    let mut app = WgpuApp::new(mikui_graphics::Scene::new(mikui_graphics::Size::new(
        64.0, 64.0,
    )));
    assert!(app.slug_font_id().is_some());
    app.set_text_system(Arc::new(mikui_text::BitmapTextSystem::new()));
    assert_eq!(app.slug_font_id(), None);
    assert_eq!(app.slug_font_id_bold(), None);
    assert_eq!(app.slug_font_id_medium(), None);
}

/// Every printable ASCII character and the Latin-1 letters resolve to a real
/// glyph (not `.notdef`) in each default face.
#[test]
fn default_faces_cover_ascii_and_latin1_letters() {
    let latin1_letters = ('\u{C0}'..='\u{FF}')
        .filter(|c| *c != '\u{D7}' && *c != '\u{F7}')
        .chain(['\u{AA}', '\u{B5}', '\u{BA}']);
    let chars: Vec<char> = ('\u{20}'..='\u{7E}').chain(latin1_letters).collect();
    assert_eq!(chars.len(), 95 + 62 + 3);
    for (name, bytes) in [
        ("Regular", lato_regular_bytes()),
        ("Medium", lato_medium_bytes()),
        ("Bold", lato_bold_bytes()),
    ] {
        let face = SfntFace::parse(Arc::from(bytes), 0).expect(name);
        for ch in &chars {
            let glyph = face.glyph_index(*ch);
            assert!(
                glyph.is_some_and(|glyph| glyph != 0),
                "Lato {name}: U+{:04X} {ch:?} resolves to {glyph:?}",
                *ch as u32
            );
        }
    }
}
