//! The four Sheet examples. The DOM host moves each authored panel into a
//! shared `WebSheet`. The browser canvas host has no Sheet mount.
use mikui_core::components::{
    ButtonSize, Component, Field, FieldGroup, Label, Text, TextField, View,
};
use mikui_core::headless::ButtonVariant;
use mikui_core::layout::Direction;
#[cfg(any(test, all(target_arch = "wasm32", not(feature = "webgpu-canvas"))))]
use mikui_core::overlay::Side;

use super::{viewer_button::button, viewer_rows::Rows, viewer_rtl::localized};

/// The opening button. The class names pair it with its panel.
fn trigger(key: &str, label: &str) -> impl Component {
    button(label, ButtonVariant::Outline, ButtonSize::Default).class(format!("sheet-trigger-{key}"))
}

fn closer(label: &str) -> impl Component {
    button(label, ButtonVariant::Outline, ButtonSize::Default).class("sheet-close")
}

/// The panel's content with structural hooks only. `WebSheet` has no header,
/// title, description or footer parts, so these carry no styling.
fn panel(key: &str, side: &str, title: &str, description: &str) -> View {
    View::new()
        .class(format!("sheet-content sheet-for-{key} sheet-side-{side}"))
        .child(
            View::new()
                .child(Text::new(title).class("sheet-title"))
                .child(Text::new(description)),
        )
}

/// The example's own label and input pair.
fn field(id: &str, label: &str, value: &str) -> View {
    View::new()
        .class("flex flex-col gap-3")
        .child(Label::new(label).for_id(id))
        .child(TextField::new(value).id(id))
}

fn footer(save: &str, close: &str) -> View {
    View::new()
        .child(button(save, ButtonVariant::Primary, ButtonSize::Default))
        .child(closer(close))
}

fn launcher(trigger: impl Component + 'static, panel: View) -> View {
    View::new()
        .class("flex flex-col items-center")
        .child(trigger)
        .child(panel)
}

const EDIT: &str = "Make changes to your profile here. Click save when you're done.";

fn demo() -> View {
    launcher(
        trigger("demo", "Open"),
        panel("demo", "right", "Edit profile", EDIT)
            .child(
                View::new()
                    .class("flex flex-col gap-6 px-4")
                    .child(field("sheet-demo-name", "Name", "Pedro Duarte"))
                    .child(field("sheet-demo-username", "Username", "@peduarte")),
            )
            .child(footer("Save changes", "Close")),
    )
}

const LOREM: &str = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum.";

fn side_sheet(side: &str, label: &str) -> View {
    let body = (0..10).fold(View::new().class("flex flex-col px-4"), |body, _| {
        body.child(Text::new(LOREM).class("mb-2 leading-relaxed"))
    });
    launcher(
        trigger(side, label),
        panel(side, side, "Edit profile", EDIT)
            .child(body)
            .child(footer("Save changes", "Cancel")),
    )
}

fn side() -> View {
    // Upstream capitalizes the side with CSS.
    [
        ("top", "Top"),
        ("right", "Right"),
        ("bottom", "Bottom"),
        ("left", "Left"),
    ]
    .into_iter()
    .fold(
        View::new().class("flex flex-wrap gap-2"),
        |row, (side, label)| row.child(side_sheet(side, label)),
    )
}

fn no_close_button() -> View {
    launcher(
        trigger("no-close", "Open Sheet"),
        panel(
            "no-close",
            "right",
            "No Close Button",
            "This sheet doesn't have a close button in the top-right corner. Click outside to close.",
        ),
    )
}

fn rtl() -> View {
    localized(|language| {
        let [open, title, description, name, username, save, close] = match language {
            "en" => [
                "Open",
                "Edit profile",
                EDIT,
                "Name",
                "Username",
                "Save changes",
                "Close",
            ],
            "he" => [
                "פתח",
                "עריכת פרופיל",
                "בצע שינויים בפרופיל שלך כאן. לחץ שמור כשתסיים.",
                "שם",
                "שם משתמש",
                "שמור שינויים",
                "סגור",
            ],
            _ => [
                "فتح",
                "تعديل الملف الشخصي",
                "قم بإجراء تغييرات على ملفك الشخصي هنا. انقر حفظ عند الانتهاء.",
                "الاسم",
                "اسم المستخدم",
                "حفظ التغييرات",
                "إغلاق",
            ],
        };
        let (side, direction) = if language == "en" {
            ("right", Direction::Ltr)
        } else {
            ("left", Direction::Rtl)
        };
        launcher(
            trigger("rtl", open),
            panel("rtl", side, title, description)
                .direction(direction)
                .child(
                    View::new().class("px-4").child(
                        FieldGroup::new()
                            .child(Field::new(
                                name,
                                TextField::new("Pedro Duarte").id("sheet-rtl-name"),
                            ))
                            .child(Field::new(
                                username,
                                TextField::new("peduarte").id("sheet-rtl-username"),
                            )),
                    ),
                )
                .child(footer(save, close)),
        )
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-sheet-rows.json"))
        .sample("demo", demo())
        .sample("side", side())
        .sample("no-close-button", no_close_button())
        .sample("rtl", rtl())
        .finish()
}

/// The trigger key and physical edge that `panel` wrote.
#[cfg(any(test, all(target_arch = "wasm32", not(feature = "webgpu-canvas"))))]
fn panel_config(classes: &str) -> Result<(&str, Side), String> {
    let one = |prefix: &str| {
        let mut values = classes
            .split_whitespace()
            .filter_map(|class| class.strip_prefix(prefix));
        match (values.next(), values.next()) {
            (Some(value), None) if !value.is_empty() => Ok(value),
            _ => Err(format!("a panel needs one {prefix}* class: {classes}")),
        }
    };
    let side = match one("sheet-side-")? {
        "top" => Side::Top,
        "right" => Side::Right,
        "bottom" => Side::Bottom,
        "left" => Side::Left,
        other => return Err(format!("unknown Sheet side: {other}")),
    };
    Ok((one("sheet-for-")?, side))
}

/// Hand each authored panel to a `WebSheet` with its production defaults.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount_sheets() -> Result<(), wasm_bindgen::JsValue> {
    use mikui_core::headless::Sheet;
    use mikui_web::sheet::WebSheet;
    use std::{cell::RefCell, rc::Rc};
    use wasm_bindgen::{closure::Closure, JsCast, JsValue};

    thread_local! {
        static SHEETS: RefCell<Vec<Rc<WebSheet>>> = const { RefCell::new(Vec::new()) };
    }
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| JsValue::from_str("Sheet document unavailable"))?;
    let panels = document.query_selector_all(".sheet-content")?;
    let panels: Vec<web_sys::Element> = (0..panels.length())
        .filter_map(|index| panels.item(index)?.dyn_into().ok())
        .collect();
    for content in panels {
        let classes = content.class_name();
        let (key, side) = panel_config(&classes).map_err(|error| JsValue::from_str(&error))?;
        let trigger: web_sys::HtmlElement = document
            .query_selector(&format!(".sheet-trigger-{key}"))?
            .ok_or_else(|| JsValue::from_str("Sheet trigger unavailable"))?
            .dyn_into()?;
        let title = content
            .query_selector(".sheet-title")?
            .and_then(|title| title.text_content())
            .unwrap_or_default();
        let sheet = Rc::new(WebSheet::new(
            &document,
            &title,
            Sheet::new().side(side),
            content.clone(),
            Some(trigger),
        )?);
        // The footer button closes through the owner's public method.
        if let Some(button) = content.query_selector(".sheet-close")? {
            let owner = Rc::downgrade(&sheet);
            let close = Closure::<dyn FnMut()>::new(move || {
                if let Some(sheet) = owner.upgrade() {
                    sheet.close();
                }
            });
            button.add_event_listener_with_callback("click", close.as_ref().unchecked_ref())?;
            close.forget();
        }
        SHEETS.with_borrow_mut(|sheets| sheets.push(sheet));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;

    #[test]
    fn panel_configuration_is_read_in_full_or_rejected() {
        for (name, side) in [
            ("top", Side::Top),
            ("right", Side::Right),
            ("bottom", Side::Bottom),
            ("left", Side::Left),
        ] {
            let classes = format!("sheet-content sheet-for-demo sheet-side-{name}");
            assert_eq!(panel_config(&classes), Ok(("demo", side)));
        }
        for bad in [
            "sheet-for-demo",
            "sheet-side-right",
            "sheet-for-demo sheet-side-middle",
            "sheet-for-demo sheet-side-",
            "sheet-for-demo sheet-side-left sheet-side-right",
            "sheet-for- sheet-side-left",
        ] {
            assert!(panel_config(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn every_panel_has_one_trigger() {
        let app = Mikui::new().child(examples());
        let classes: Vec<_> = app
            .tree()
            .nodes()
            .flat_map(|node| node.class.raw().split_whitespace().map(str::to_owned))
            .collect();
        let keys: Vec<_> = classes
            .iter()
            .filter_map(|class| class.strip_prefix("sheet-for-"))
            .collect();
        assert_eq!(keys.len(), 7);
        for key in keys {
            let trigger = format!("sheet-trigger-{key}");
            assert_eq!(classes.iter().filter(|class| **class == trigger).count(), 1);
        }
    }
}
