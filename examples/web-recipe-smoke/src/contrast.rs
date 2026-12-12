//! Selectable application palette using the public WebApp and real DOM controls.
use std::{cell::RefCell, rc::Rc};

use mikui_core::{
    components::{Button, Card, SegmentedSelect, Text, TextField},
    theme::ThemeMode,
};
use mikui_web::{ContrastMode, WebApp};
use wasm_bindgen::prelude::*;

thread_local! {
    static APP: RefCell<Option<Rc<RefCell<WebApp>>>> = const { RefCell::new(None) };
}

pub fn run() -> Result<(), JsValue> {
    let app = Rc::new(RefCell::new(WebApp::new("app")?));
    let contrast_app = app.clone();
    mikui_web::Mikui::new()?
        .child(
            Card::new()
                .child(Text::new("Application palette").class("title"))
                .child(Text::new("Muted supporting text remains readable.").class("muted"))
                .child(
                    Button::new("Toggle high contrast")
                        .class("contrast-switch")
                        .on_press(move || {
                            let mut app = contrast_app.borrow_mut();
                            let mode = if app.get_contrast_mode() == ContrastMode::High {
                                ContrastMode::Standard
                            } else {
                                ContrastMode::High
                            };
                            app.set_contrast_mode(mode).unwrap();
                            sync_choice(mode).unwrap();
                        }),
                )
                .child(
                    Button::new("Save changes")
                        .class("save")
                        .on_press(|| record("save;")),
                )
                .child(
                    Button::new("Unavailable")
                        .class("unavailable")
                        .disabled(true)
                        .on_press(|| record("disabled;")),
                )
                .child(TextField::new("Editable text").id("normal-field"))
                .child(
                    TextField::new("")
                        .placeholder("Placeholder text")
                        .id("placeholder-field"),
                )
                .child(
                    TextField::new("Invalid value")
                        .id("invalid-field")
                        .invalid(true),
                )
                .child(
                    TextField::new("Disabled value")
                        .id("disabled-field")
                        .disabled(true),
                )
                .child(
                    SegmentedSelect::new()
                        .class("choices")
                        .option("Map")
                        .option("Inventory")
                        .on_change(|i| record(&format!("choice:{i};"))),
                )
                .child(
                    SegmentedSelect::new()
                        .class("disabled-choices")
                        .option("Map unavailable")
                        .option("Inventory unavailable")
                        .selected(1)
                        .disabled(true),
                ),
        )
        .run()?;
    sync_choice(app.borrow().get_contrast_mode())?;
    APP.with(|owner| *owner.borrow_mut() = Some(app));
    Ok(())
}

fn sync_choice(mode: ContrastMode) -> Result<(), JsValue> {
    mikui_web::utils::document()
        .query_selector(".contrast-switch")?
        .unwrap()
        .set_attribute(
            "aria-pressed",
            if mode == ContrastMode::High {
                "true"
            } else {
                "false"
            },
        )
}

fn record(value: &str) {
    let doc = mikui_web::utils::document();
    let log = doc.get_element_by_id("events").unwrap();
    log.set_text_content(Some(&(log.text_content().unwrap_or_default() + value)));
}

#[wasm_bindgen]
pub fn contrast_theme(dark: bool) -> Result<(), JsValue> {
    APP.with(|owner| {
        owner
            .borrow()
            .as_ref()
            .unwrap()
            .borrow_mut()
            .set_theme_mode(if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            })
    })
}
