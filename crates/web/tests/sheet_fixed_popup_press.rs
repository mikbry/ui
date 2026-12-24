#![cfg(target_arch = "wasm32")]
//! A press on the Sheet's own content never closes it, wherever that content is
//! painted; a press on the backdrop does (#1244).
use mikui_core::headless::Sheet;
use mikui_web::sheet::WebSheet;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Document, Element, EventTarget, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

fn document() -> Document {
    web_sys::window().unwrap().document().unwrap()
}

struct Mount {
    sheet: WebSheet,
    popup: HtmlElement,
    inner: HtmlElement,
    /// A point outside the panel rectangle, on the popup.
    outside: (f64, f64),
    /// A point inside the panel rectangle, on the inner content.
    inside: (f64, f64),
}

impl Drop for Mount {
    fn drop(&mut self) {
        self.popup.remove();
        self.inner.remove();
    }
}

fn element(tag: &str, style: &str) -> HtmlElement {
    let e = document()
        .create_element(tag)
        .unwrap()
        .dyn_into::<HtmlElement>()
        .unwrap();
    e.set_attribute("style", style).unwrap();
    e
}

fn mount() -> Mount {
    let doc = document();
    let content = doc.create_element("div").unwrap();
    let inner = element("p", "margin:0;height:20px;");
    inner.set_text_content(Some("content"));
    let popup = element(
        "div",
        "position:fixed;left:0;top:0;width:10px;height:10px;background:red;",
    );
    popup.set_text_content(Some("popup"));
    content.append_child(&inner).unwrap();
    content.append_child(&popup).unwrap();
    let sheet = WebSheet::new(&doc, "Sheet", Sheet::new(), content, None).unwrap();
    sheet.open().unwrap();
    let panel = sheet.element().get_bounding_client_rect();
    let viewport = doc.document_element().unwrap();
    let (vw, vh) = (
        viewport.client_width() as f64,
        viewport.client_height() as f64,
    );
    // Put the popup on whichever side of the viewport the panel does not cover.
    let (px, py) = if panel.left() >= 20.0 {
        (panel.left() / 2.0 - 5.0, vh / 2.0 - 5.0)
    } else if panel.right() <= vw - 20.0 {
        ((panel.right() + vw) / 2.0 - 5.0, vh / 2.0 - 5.0)
    } else if panel.top() >= 20.0 {
        (vw / 2.0 - 5.0, panel.top() / 2.0 - 5.0)
    } else {
        ((vw / 2.0) - 5.0, (panel.bottom() + vh) / 2.0 - 5.0)
    };
    popup
        .style()
        .set_property("left", &format!("{px}px"))
        .unwrap();
    popup
        .style()
        .set_property("top", &format!("{py}px"))
        .unwrap();
    let outside = (px + 5.0, py + 5.0);
    let inner_rect = inner.get_bounding_client_rect();
    let inside = (
        inner_rect.left() + inner_rect.width() / 2.0,
        inner_rect.top() + inner_rect.height() / 2.0,
    );
    let outside_panel = |(x, y): (f64, f64)| {
        x < panel.left() || x > panel.right() || y < panel.top() || y > panel.bottom()
    };
    assert!(outside_panel(outside), "popup point must be outside panel");
    assert!(!outside_panel(inside), "content point must be inside panel");
    let hit: Element = doc
        .element_from_point(outside.0 as f32, outside.1 as f32)
        .expect("element at popup point");
    assert!(
        popup.contains(Some(&hit)),
        "popup must be hit at its point, got {}",
        hit.tag_name()
    );
    Mount {
        sheet,
        popup,
        inner,
        outside,
        inside,
    }
}

/// Dispatch a primary, button-0, bubbling, cancelable `pointerdown`.
fn pointerdown(target: &EventTarget, (x, y): (f64, f64)) {
    let init = js_sys::Object::new();
    for (key, value) in [
        ("bubbles", true.into()),
        ("cancelable", true.into()),
        ("isPrimary", true.into()),
        ("button", 0.into()),
        ("clientX", x.into()),
        ("clientY", y.into()),
    ] {
        js_sys::Reflect::set(&init, &key.into(), &value).unwrap();
    }
    let ctor = js_sys::Reflect::get(&js_sys::global(), &"PointerEvent".into()).unwrap();
    let event = js_sys::Reflect::construct(
        ctor.unchecked_ref::<js_sys::Function>(),
        &js_sys::Array::of2(&"pointerdown".into(), &init),
    )
    .unwrap();
    target
        .dispatch_event(event.unchecked_ref::<web_sys::Event>())
        .unwrap();
}

#[wasm_bindgen_test]
fn pressing_fixed_popup_inside_sheet_keeps_sheet_open() {
    let m = mount();
    pointerdown(&m.popup, m.outside);
    assert!(
        m.sheet.is_open(),
        "pressing a popup inside the Sheet closed the Sheet"
    );
    assert!(
        m.sheet.element().has_attribute("open"),
        "dialog lost its open attribute"
    );
}

#[wasm_bindgen_test]
fn pressing_backdrop_outside_panel_closes_sheet() {
    let m = mount();
    pointerdown(&m.sheet.element(), m.outside);
    assert!(!m.sheet.is_open(), "backdrop press must close the Sheet");
    assert!(!m.sheet.element().has_attribute("open"));
}

#[wasm_bindgen_test]
fn pressing_content_inside_panel_keeps_sheet_open() {
    let m = mount();
    pointerdown(&m.inner, m.inside);
    assert!(m.sheet.is_open(), "content press must keep the Sheet open");
    assert!(m.sheet.element().has_attribute("open"));
}

/// The dialog is also the target of a press on its own padding, so only the
/// panel rectangle tells that press from one on the backdrop.
#[wasm_bindgen_test]
fn pressing_panel_padding_keeps_sheet_open() {
    let m = mount();
    let dialog = m.sheet.element();
    let panel = dialog.get_bounding_client_rect();
    let padding = (panel.left() + 6.0, panel.top() + 6.0);
    let hit = document()
        .element_from_point(padding.0 as f32, padding.1 as f32)
        .expect("element at padding point");
    assert!(
        hit.is_same_node(Some(dialog.as_ref())),
        "padding must hit the dialog, got {}",
        hit.tag_name()
    );
    pointerdown(&dialog, padding);
    assert!(m.sheet.is_open(), "padding press must keep the Sheet open");
    assert!(dialog.has_attribute("open"));
}
