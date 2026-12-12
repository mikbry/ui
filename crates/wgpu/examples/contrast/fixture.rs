use super::backend::{
    app::{ContrastMode, ContrastPreference, WgpuApp},
    bridge::WgpuRendererRegistry,
};
use mikui_core::components::{Button, Mikui, Text, TextField, View};
use mikui_runtime::ButtonVariant;

pub fn demo(scale: f32) -> (WgpuApp, ContrastPreference) {
    let preference = ContrastPreference::default();
    let high = preference.clone();
    let standard = preference.clone();
    let core = Mikui::new().child(
        View::new()
            .class("p-4 gap-3 flex-col")
            .child(Text::new("Native semantic contrast"))
            .child(Text::new("Muted text").class("text-muted-foreground"))
            .child(Button::new("High contrast").on_press(move || high.select(ContrastMode::High)))
            .child(
                Button::new("Standard contrast")
                    .variant(ButtonVariant::Outline)
                    .on_press(move || standard.select(ContrastMode::Standard)),
            )
            .child(Button::new("Disabled action").disabled(true))
            .child(
                Button::new("Destructive action")
                    .variant(ButtonVariant::Destructive)
                    .on_press(|| {}),
            )
            .child(TextField::new("Selected value").invalid(true))
            .child(TextField::new("").placeholder("Placeholder"))
            .child(TextField::new("Disabled value").disabled(true)),
    );
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.enable_contrast(preference.clone()).unwrap();
    app.set_surface_size(800, 1200, 1.0);
    app.set_ui_scale(scale);
    (app, preference)
}
