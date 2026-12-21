//! Base Nova Breadcrumb demos, MIT. See viewer-reference/LICENSE.md.
use mikui_core::components::{
    Breadcrumb, Button, ButtonIconPosition, ButtonSize, Icon, IconLabel, View,
};
use mikui_core::headless::ButtonVariant;

use super::{viewer_icons::document, viewer_rows::Rows, viewer_rtl::localized};

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-breadcrumb-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("separator", separator())
        .sample("dropdown", dropdown())
        .sample("ellipsis", ellipsis())
        .sample("link", link())
        .sample("rtl", rtl())
        .finish()
}

// Lucide (ISC, see viewer-reference/LICENSE-lucide.txt).
const MORE: &str = r#"<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>"#;
const DOWN: &str = r#"<path d="m6 9 6 6 6-6"/>"#;

fn arrow() -> Icon {
    Icon::from_document(
        document(r#"<path d="m9 18 6-6-6-6"/>"#),
        IconLabel::Decorative,
    )
}

fn dot() -> Icon {
    Icon::from_document(
        document(r#"<circle cx="12" cy="12" r="1"/>"#),
        IconLabel::Decorative,
    )
}

fn demo() -> View {
    let trigger = Button::new("")
        .accessible_name("Toggle menu")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::IconSm)
        .icon(ButtonIconPosition::Start, document(MORE))
        .on_press(|| {})
        .class("breadcrumb-menu");
    Breadcrumb::list()
        .link("Home", "#")
        .separator(arrow())
        .control(trigger)
        .separator(arrow())
        .link("Components", "#")
        .separator(arrow())
        .page("Breadcrumb")
}

fn basic() -> View {
    Breadcrumb::list()
        .link("Home", "#")
        .separator(arrow())
        .link("Components", "#")
        .separator(arrow())
        .page("Breadcrumb")
}

fn separator() -> View {
    Breadcrumb::list()
        .link("Home", "/")
        .separator(dot())
        .link("Components", "/components")
        .separator(dot())
        .page("Breadcrumb")
}

fn trail(language: &str) -> View {
    let [home, components, page] = match language {
        "ar" => ["الرئيسية", "المكونات", "مسار التنقل"],
        "he" => ["בית", "רכיבים", "פירורי לחם"],
        _ => ["Home", "Components", "Breadcrumb"],
    };
    let trigger = Button::new(components)
        .variant(ButtonVariant::Link)
        .size(ButtonSize::Inline)
        .icon(ButtonIconPosition::End, document(DOWN))
        .on_press(|| {})
        .class(if language == "en" {
            "breadcrumb-menu"
        } else {
            "breadcrumb-menu-local"
        });
    Breadcrumb::list()
        .link(home, "/")
        .separator(dot())
        .control(trigger)
        .separator(dot())
        .page(page)
}

fn dropdown() -> View {
    trail("en")
}

fn ellipsis() -> View {
    Breadcrumb::list()
        .link("Home", "/")
        .separator(arrow())
        .ellipsis(Icon::from_document(document(MORE), IconLabel::Decorative))
        .separator(arrow())
        .link("Components", "/docs/components")
        .separator(arrow())
        .page("Breadcrumb")
}

fn link() -> View {
    Breadcrumb::list()
        .link("Home", "#link-component")
        .separator(arrow())
        .link("Components", "#link-component")
        .separator(arrow())
        .page("Breadcrumb")
}

fn rtl() -> View {
    localized(trail)
}

#[cfg(target_arch = "wasm32")]
fn menu(local: bool) -> mikui_core::headless::Dropdown {
    let language = if local {
        super::viewer_rtl::language_code()
    } else {
        "en"
    };
    let [docs, themes, github] = match language {
        "ar" => ["التوثيق", "السمات", "جيت هاب"],
        "he" => ["תיעוד", "ערכות נושא", "גיטהאב"],
        _ => ["Documentation", "Themes", "GitHub"],
    };
    mikui_core::headless::Dropdown::builder()
        .item(docs)
        .item(themes)
        .item(github)
        .build()
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn canvas_menus(
    app: &mikui_core::components::Mikui,
) -> Vec<mikui_web::canvas::CanvasDropdown> {
    app.tree()
        .nodes()
        .filter_map(|node| {
            let local = match node.class.raw() {
                "breadcrumb-menu" => false,
                "breadcrumb-menu-local" => true,
                _ => return None,
            };
            Some(mikui_web::canvas::CanvasDropdown::new(node.id, menu(local)))
        })
        .collect()
}

#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount_menus() -> Result<(), wasm_bindgen::JsValue> {
    use mikui_web::dropdown::{WebDropdown, WebDropdownLayer};
    use std::cell::RefCell;
    use wasm_bindgen::{JsCast, JsValue};

    thread_local! {
        static MENUS: RefCell<Vec<WebDropdown>> = const { RefCell::new(Vec::new()) };
    }
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| JsValue::from_str("Breadcrumb document unavailable"))?;
    let layer = WebDropdownLayer::new(&document)?;
    for row in ["demo", "dropdown", "rtl"] {
        let trigger = document
            .query_selector(&format!(".sample-id-{row} button.btn"))?
            .ok_or_else(|| JsValue::from_str("Breadcrumb trigger unavailable"))?;
        let parent = trigger
            .parent_element()
            .ok_or_else(|| JsValue::from_str("Missing BreadcrumbItem"))?;
        let popup = WebDropdown::with_trigger(&layer, trigger.dyn_into()?, menu(row == "rtl"))?;
        parent.append_child(&popup.element())?;
        MENUS.with_borrow_mut(|menus| menus.push(popup));
    }
    Ok(())
}
