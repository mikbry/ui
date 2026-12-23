#![cfg(target_arch = "wasm32")]

use std::{cell::RefCell, rc::Rc};

use mikui_core::{
    headless::Sheet,
    overlay::{OverlayStack, Side},
};
use mikui_runtime::NodeId;
use mikui_web::{
    dialog::{WebDialog, WebDialogLayer},
    drawer::WebDrawer,
    prelude::*,
    sheet::WebSheet,
};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::HtmlElement;

wasm_bindgen_test_configure!(run_in_browser);

fn line_height(root: &web_sys::Element, text: &str) -> f64 {
    let nodes = root.query_selector_all("p").unwrap();
    let node = (0..nodes.length())
        .map(|index| nodes.item(index).unwrap())
        .find(|node| node.text_content().as_deref() == Some(text))
        .unwrap();
    let style = web_sys::window()
        .unwrap()
        .get_computed_style(node.unchecked_ref())
        .unwrap()
        .unwrap();
    let value = style.get_property_value("line-height").unwrap();
    value
        .strip_suffix("px")
        .and_then(|px| px.parse().ok())
        .unwrap_or_else(|| panic!("{text}: {value}"))
}

/// Sizes and leading classes, whatever line height the page sets.
#[wasm_bindgen_test]
fn text_line_height_follows_its_classes_and_not_the_page() {
    let cases = [
        ("text-xs", 16.),
        ("text-sm", 20.),
        ("text-base", 24.),
        ("text-lg", 28.),
        ("text-xl", 28.),
        ("text-2xl", 32.),
        ("text-3xl", 36.),
        ("text-4xl", 40.),
        ("text-sm leading-none", 14.),
        ("text-sm leading-tight", 17.5),
        ("leading-snug text-sm", 19.25),
        ("text-sm leading-normal", 21.),
        ("leading-relaxed text-sm", 22.75),
        ("text-base leading-snug", 22.),
    ];
    let body = document().body().unwrap();
    let css = document().create_element("style").unwrap();
    css.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    document().head().unwrap().append_child(&css).unwrap();
    let host: HtmlElement = document()
        .create_element("div")
        .unwrap()
        .dyn_into()
        .unwrap();
    host.set_id("app");
    body.append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    // Mounted on the body, outside the root.
    let layer = WebDialogLayer::new(
        &document(),
        Rc::new(RefCell::new(OverlayStack::default())),
        |_| NodeId::from_raw(1, 0),
    )
    .unwrap();
    let content = || document().create_element("p").unwrap();
    let dialog = WebDialog::new(&layer, "Dialog", None, content(), None).unwrap();
    let drawer =
        WebDrawer::new(&layer, "Drawer", None, content(), None, Side::Right, 320.).unwrap();
    let sheet = WebSheet::new(&document(), "Sheet", Sheet::new(), content(), None).unwrap();
    let view = cases.iter().fold(View::new(), |view, (class, _)| {
        view.child(Text::new(*class).class(*class))
    });
    let mount = app
        .child(
            view.child(Text::new("no class"))
                .child(Table::new().row(TableRow::new().cell(TableCell::text("table"))))
                .child(
                    Table::new().class("text-lg").row(
                        TableRow::new().cell(TableCell::text("large table")).cell(
                            TableCell::new()
                                .class("text-4xl")
                                .child(Text::new("large cell")),
                        ),
                    ),
                )
                .child(
                    Table::new()
                        .class("leading-tight")
                        .row(TableRow::new().cell(TableCell::text("tight table"))),
                ),
        )
        .mount()
        .unwrap();
    let ratio = |element: &web_sys::Element| {
        let style = web_sys::window()
            .unwrap()
            .get_computed_style(element)
            .unwrap()
            .unwrap();
        let px = |name: &str| -> f64 {
            let value = style.get_property_value(name).unwrap();
            value.strip_suffix("px").unwrap().parse().unwrap()
        };
        px("line-height") / px("font-size")
    };
    for page in ["1", "1.5", "2"] {
        body.style().set_property("line-height", page).unwrap();
        for (name, element) in [
            ("root", mount.root()),
            ("dialog", dialog.element().as_ref()),
            ("drawer", drawer.element().as_ref()),
            ("sheet", sheet.element().as_ref()),
        ] {
            let actual = ratio(element);
            assert!(
                (actual - 1.5).abs() < 0.01,
                "{name} in a page of {page}: {actual}"
            );
        }
        for (class, expected) in cases.into_iter().chain([
            ("table", 20.),
            ("tight table", 17.5),
            ("large table", 28.),
            ("large cell", 40.),
        ]) {
            let actual = line_height(mount.root(), class);
            assert!(
                (actual - expected).abs() < 0.02,
                "{class} in a page of {page}: {actual} instead of {expected}"
            );
        }
    }
    body.style().remove_property("line-height").unwrap();
    css.remove();
    host.remove();
}
