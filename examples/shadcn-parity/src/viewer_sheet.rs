//! The four Sheet examples. The DOM host moves each authored panel into a
//! shared `WebSheet`. The browser canvas host has no Sheet mount.
use mikui_core::components::{ButtonSize, Component, Label, Text, TextField, View};
use mikui_core::headless::ButtonVariant;
use mikui_core::layout::Direction;

use super::{viewer_button::button, viewer_rows::Rows, viewer_rtl::localized};

/// The opening button. The class names pair it with its panel.
fn trigger(key: &str, label: &str) -> impl Component {
    button(label, ButtonVariant::Outline, ButtonSize::Default).class(format!("sheet-trigger-{key}"))
}

fn closer(label: &str) -> impl Component {
    button(label, ButtonVariant::Outline, ButtonSize::Default).class("sheet-close")
}

fn panel(key: &str, side: &str, title: &str, description: &str) -> View {
    View::new()
        .class(format!(
            "sheet-content sheet-for-{key} sheet-side-{side} flex flex-col gap-4"
        ))
        .child(
            View::new()
                .class("flex flex-col gap-1.5 p-4")
                .child(Text::new(title).class("sheet-title font-medium"))
                .child(Text::new(description).class("text-sm text-muted-foreground")),
        )
}

fn field(id: &str, label: &str, value: &str) -> View {
    View::new()
        .class("flex flex-col gap-3")
        .child(Label::new(label).for_id(id))
        .child(TextField::new(value).id(id))
}

fn footer(save: &str, close: &str) -> View {
    View::new()
        .class("flex flex-col gap-2 p-4")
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

fn side_sheet(side: &str) -> View {
    let body = (0..10).fold(View::new().class("flex flex-col px-4"), |body, _| {
        body.child(Text::new(LOREM).class("mb-2 leading-relaxed"))
    });
    launcher(
        trigger(side, side),
        panel(side, side, "Edit profile", EDIT)
            .child(body)
            .child(footer("Save changes", "Cancel")),
    )
}

fn side() -> View {
    ["top", "right", "bottom", "left"]
        .into_iter()
        .fold(View::new().class("flex flex-wrap gap-2"), |row, side| {
            row.child(side_sheet(side))
        })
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
                    View::new()
                        .class("flex flex-col gap-6 px-4")
                        .child(field("sheet-rtl-name", name, "Pedro Duarte"))
                        .child(field("sheet-rtl-username", username, "peduarte")),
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

/// Hand each authored panel to a `WebSheet`, keeping the pinned responsive
/// extent: three quarters of the width, at most 384px from 640px, or half the
/// height for the top and bottom edges.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount_sheets() -> Result<(), wasm_bindgen::JsValue> {
    use mikui_core::{headless::Sheet, overlay::Side};
    use mikui_web::sheet::WebSheet;
    use std::{cell::RefCell, rc::Rc};
    use wasm_bindgen::{closure::Closure, JsCast, JsValue};

    thread_local! {
        static SHEETS: RefCell<Vec<Rc<WebSheet>>> = const { RefCell::new(Vec::new()) };
    }
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("Sheet window unavailable"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("Sheet document unavailable"))?;
    let size = |value: Result<JsValue, JsValue>| value.map(|v| v.as_f64().unwrap_or_default());
    let width = size(window.inner_width())? as f32;
    let height = size(window.inner_height())? as f32;
    let panels = document.query_selector_all(".sheet-content")?;
    let panels: Vec<web_sys::Element> = (0..panels.length())
        .filter_map(|index| panels.item(index)?.dyn_into().ok())
        .collect();
    for content in panels {
        let classes = content.class_name();
        let named = |prefix: &str| {
            classes
                .split_whitespace()
                .find_map(|class| class.strip_prefix(prefix))
                .ok_or_else(|| JsValue::from_str("Sheet panel is missing its class"))
        };
        let side = match named("sheet-side-")? {
            "top" => Side::Top,
            "bottom" => Side::Bottom,
            "left" => Side::Left,
            _ => Side::Right,
        };
        let extent = match side {
            Side::Top | Side::Bottom => height / 2.0,
            _ if width >= 640.0 => (width * 0.75).min(384.0),
            _ => width * 0.75,
        };
        let trigger: web_sys::HtmlElement = document
            .query_selector(&format!(".sheet-trigger-{}", named("sheet-for-")?))?
            .ok_or_else(|| JsValue::from_str("Sheet trigger unavailable"))?
            .dyn_into()?;
        let title = content
            .query_selector(".sheet-title")?
            .and_then(|title| title.text_content())
            .unwrap_or_default();
        let sheet = Rc::new(WebSheet::new(
            &document,
            &title,
            Sheet::new().side(side).extent(extent),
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
