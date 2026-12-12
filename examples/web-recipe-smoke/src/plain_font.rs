//! Opt-in font roles through the normal application entry point.
use mikui_core::components::{Button, Card, Text, TextField};
use mikui_web::{FontMode, Mikui, WebApp};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::prelude::*;

thread_local! {
    static APP: RefCell<Option<Rc<RefCell<WebApp>>>> = const { RefCell::new(None) };
    static PEER: RefCell<Option<WebApp>> = const { RefCell::new(None) };
}

pub fn run() -> Result<(), JsValue> {
    let ui = Mikui::new()?;
    let app = ui.app();
    let choice = app.clone();
    ui.child(
        Card::new()
            .class("mikui-font-scope")
            .child(Text::new("Opt-in application font").class("title"))
            .child(
                Button::new("Use plain font")
                    .class("font-switch")
                    .on_press(move || {
                        let mut app = choice.borrow_mut();
                        let mode = if app.get_font_mode() == FontMode::Plain {
                            FontMode::Authored
                        } else {
                            FontMode::Plain
                        };
                        app.set_font_mode(mode).unwrap();
                        sync_choice(mode).unwrap();
                    }),
            )
            // This existing test face contains only these scalars. No remote
            // font or production-default font substitution is involved.
            .child(
                Text::new("AVO QOg é AVO QOg é AVO QOg é AVO QOg é AVO QOg é AVO QOg é AVO QOg é AVO QOg é")
                    .class("story mikui-font-decorative"),
            )
            .child(Text::new("Body text stays plain: 日本字 Ω").class("body-copy"))
            .child(
                TextField::new("AVO QOg é")
                    .id("font-field")
                    .class("mikui-font-decorative"),
            )
            .child(
                Button::new("AVO QOg é")
                    .class("font-action mikui-font-decorative")
                    .on_press(|| {
                        let log = mikui_web::utils::document().get_element_by_id("events").unwrap();
                        log.set_text_content(Some(&(log.text_content().unwrap_or_default() + "action;")));
                    }),
            )
            .child(
                Button::new("Unavailable")
                    .class("unavailable")
                    .disabled(true),
            ),
    )
    .run()?;
    sync_choice(app.borrow().get_font_mode())?;
    APP.with(|owner| *owner.borrow_mut() = Some(app));
    Ok(())
}

fn sync_choice(mode: FontMode) -> Result<(), JsValue> {
    mikui_web::utils::document()
        .query_selector(".font-switch")?
        .unwrap()
        .set_attribute(
            "aria-pressed",
            if mode == FontMode::Plain {
                "true"
            } else {
                "false"
            },
        )
}

/// A separate mount must observe and retain the live document preference.
#[wasm_bindgen]
pub fn font_peer(action: &str) -> Result<bool, JsValue> {
    let plain = PEER.with(|peer| {
        let mut peer = peer.borrow_mut();
        if action == "drop" {
            *peer = None;
            return Ok(false);
        }
        if action == "new" {
            *peer = Some(WebApp::new("font-peer")?);
        }
        let app = peer
            .as_mut()
            .ok_or_else(|| JsValue::from_str("Create peer first"))?;
        match action {
            "new" | "get" => {}
            "mount" => app.mount()?,
            "theme" => app.set_theme_mode(mikui_core::theme::ThemeMode::Dark)?,
            "plain" => app.set_font_mode(FontMode::Plain)?,
            "authored" => app.set_font_mode(FontMode::Authored)?,
            _ => return Err(JsValue::from_str("Unknown peer action")),
        }
        Ok(app.get_font_mode() == FontMode::Plain)
    })?;
    APP.with(|app| sync_choice(app.borrow().as_ref().unwrap().borrow().get_font_mode()))?;
    Ok(plain)
}
