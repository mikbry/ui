use super::backend::{
    app::{FontFaces, FontMode, FontPreference, WgpuApp},
    bridge::WgpuRendererRegistry,
};
use mikui_core::components::{Button, Mikui, Text, View};
use mikui_text::CompositeTextSystem;
use std::sync::Arc;

pub fn demo(scale: f32) -> (WgpuApp, FontPreference) {
    let mut system = CompositeTextSystem::new();
    let authored = system
        .register_sfnt_face(
            Arc::from(&include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf")[..]),
            0,
        )
        .unwrap();
    let mut register =
        |bytes: &'static [u8]| system.register_sfnt_face(Arc::from(bytes), 0).unwrap();
    let plain = FontFaces {
        regular: register(include_bytes!(
            "../../../text/tests/fixtures/lato/Lato-Regular.ttf"
        )),
        bold: Some(register(include_bytes!(
            "../../../text/tests/fixtures/lato/Lato-Bold.ttf"
        ))),
        medium: Some(register(include_bytes!(
            "../../../text/tests/fixtures/lato/Lato-Medium.ttf"
        ))),
    };
    let preference = FontPreference::default();
    let select = preference.clone();
    let restore = preference.clone();
    let core = Mikui::new().child(
        View::new()
            .class("p-4 gap-3 flex-col")
            .child(Text::new("Application font preference").class("font-bold"))
            .child(View::new().class("w-68 shrink-0").child(Text::new("A decorative display face can change to a plain body face. Read this paragraph, select the plain font, then restore the authored font. The controls follow the new wrapping.")))
            .child(View::new().class("w-68 shrink-0").child(Text::from_markup("Positioned <strong>bold text</strong> and a missing glyph: 🦀")))
            .child(Button::new("Use plain font").on_press(move || select.select(FontMode::Plain)))
            .child(Button::new("Restore authored font").on_press(move || restore.select(FontMode::Authored)))
            .child(Button::new("Disabled action").disabled(true)),
    );
    let mut app = WgpuApp::with_app_tree_and_text_system(
        core,
        WgpuRendererRegistry::with_defaults(),
        Arc::new(system),
    );
    app.set_slug_font_id(Some(authored));
    // The authored display fixture has one face; keep its exact choices.
    app.set_slug_font_id_bold(Some(authored));
    app.set_slug_font_id_medium(Some(authored));
    app.enable_plain_font(plain, preference.clone()).unwrap();
    app.set_surface_size(640, 960, 1.0);
    app.set_ui_scale(scale);
    (app, preference)
}
