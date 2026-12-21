#![cfg(target_arch = "wasm32")]

use mikui_core::components::{input_otp::InputOtpPattern, InputOtp};
use mikui_runtime::NodeKind;
use mikui_web::{utils::document, Mikui};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Event, HtmlElement, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

fn native_edit(input: &HtmlInputElement, value: &str, caret: u32) {
    input.set_value(value);
    input.set_selection_range(caret, caret).unwrap();
    input.dispatch_event(&Event::new("input").unwrap()).unwrap();
}

#[wasm_bindgen_test]
fn projected_editor_restores_rejected_edits_and_emits_committed_changes() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();

    let events = Rc::new(RefCell::new(Vec::new()));
    let (changes, completions) = (events.clone(), events.clone());
    let mount = app
        .child(
            InputOtp::new(4)
                .display_slots()
                .pattern(InputOtpPattern::Digits)
                .accessible_name("Verification code")
                .on_change(move |value| changes.borrow_mut().push(format!("change {value}")))
                .on_complete(move || completions.borrow_mut().push("complete".to_owned())),
        )
        .mount()
        .unwrap();
    let editor: HtmlInputElement = mount
        .root()
        .query_selector("input")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    let slots = mount
        .root()
        .query_selector_all("[data-slot=input-otp-slot]")
        .unwrap();
    assert_eq!(
        mount.root().query_selector_all("input").unwrap().length(),
        1
    );
    assert_eq!(slots.length(), 4);
    assert_eq!(editor.tab_index(), 0);
    assert_eq!(editor.closest("[aria-hidden=true]").unwrap(), None);
    assert_eq!(
        editor.get_attribute("aria-label").as_deref(),
        Some("Verification code")
    );
    assert_eq!(
        editor.get_attribute("autocomplete").as_deref(),
        Some("one-time-code")
    );
    assert_eq!(editor.pattern(), "[0-9]*");
    let slot = |index| {
        slots
            .item(index)
            .unwrap()
            .dyn_into::<HtmlElement>()
            .unwrap()
    };
    assert_eq!(slot(0).tab_index(), -1);
    assert!(slot(0).closest("[aria-hidden=true]").unwrap().is_some());
    let active_slots = || {
        mount
            .root()
            .query_selector_all("[data-active=true]")
            .unwrap()
            .length()
    };
    assert_eq!(active_slots(), 0);

    slot(0).click();
    assert!(editor.matches(":focus").unwrap());
    assert_eq!(
        slot(0).get_attribute("data-active").as_deref(),
        Some("true")
    );
    native_edit(&editor, "12", 2);
    assert_eq!(&*events.borrow(), &["change 12"]);
    assert_eq!(slot(0).text_content().as_deref(), Some("1"));
    assert_eq!(slot(1).text_content().as_deref(), Some("2"));

    editor
        .set_selection_range_with_direction(0, 1, "backward")
        .unwrap();
    editor
        .dispatch_event(&Event::new("selectionchange").unwrap())
        .unwrap();
    native_edit(&editor, "A234", 4);
    assert_eq!(editor.value(), "12");
    assert_eq!(editor.selection_start().unwrap(), Some(0));
    assert_eq!(editor.selection_end().unwrap(), Some(1));
    assert_eq!(
        editor.selection_direction().unwrap().as_deref(),
        Some("backward")
    );
    assert_eq!(&*events.borrow(), &["change 12"]);
    assert_eq!(
        slot(0).get_attribute("data-active").as_deref(),
        Some("true")
    );

    native_edit(&editor, "1234", 4);
    native_edit(&editor, "1234", 4);
    editor.blur().unwrap();
    assert!(!editor.matches(":focus").unwrap());
    assert_eq!(active_slots(), 0);
    assert_eq!(editor.value(), "1234");
    assert_eq!(slot(3).text_content().as_deref(), Some("4"));
    assert_eq!(&*events.borrow(), &["change 12", "change 1234", "complete"]);
    {
        let tree = mount.tree();
        let field = tree
            .nodes()
            .find_map(|node| match &node.kind {
                NodeKind::TextField(field) => Some(field),
                _ => None,
            })
            .unwrap();
        assert_eq!(field.value, "1234");
        assert_eq!(tree.focused_text_field(), None);
    }

    let (root, field, text) = {
        let tree = mount.tree();
        let find = |is_field| {
            tree.nodes()
                .find(|node| match node.kind {
                    NodeKind::TextField(_) => is_field,
                    NodeKind::Text(_) => !is_field,
                    _ => false,
                })
                .unwrap()
                .id
        };
        (tree.root(), find(true), find(false))
    };
    assert!(mount
        .insert_child(root, None, InputOtp::new(4).display_slots())
        .is_err());
    assert!(mount.set_text(field, "fake").is_err());
    assert!(mount.set_text(text, "fake").is_err());
    assert!(mount
        .set_text_field_state(field, "0000", "", false)
        .is_err());
    assert_eq!(editor.value(), "1234");
    assert_eq!(slot(0).text_content().as_deref(), Some("1"));
    drop(mount);
    assert!(!editor.is_connected());
    native_edit(&editor, "5", 1);
    assert_eq!(&*events.borrow(), &["change 12", "change 1234", "complete"]);
    assert_eq!(slot(0).text_content().as_deref(), Some("1"));
    host.remove();
}

#[wasm_bindgen_test]
fn responsive_width_utilities_can_override_field_group_width() {
    use mikui_core::components::{FieldGroup, FieldWidth};

    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let mount = app
        .child(
            FieldGroup::new()
                .width(FieldWidth::Md)
                .class("w-48 md:w-80"),
        )
        .mount()
        .unwrap();
    let group = mount
        .root()
        .query_selector(".w-48")
        .unwrap()
        .unwrap()
        .dyn_into::<HtmlElement>()
        .unwrap();
    let defaults = document().create_element("style").unwrap();
    defaults.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    document().head().unwrap().append_child(&defaults).unwrap();
    assert_eq!(group.get_bounding_client_rect().width(), 192.0);

    let utilities = document().create_element("style").unwrap();
    utilities.set_text_content(Some(
        r"@media (min-width: 1px) { .md\:w-80 { width: 320px } }",
    ));
    document().head().unwrap().append_child(&utilities).unwrap();
    assert_eq!(group.get_bounding_client_rect().width(), 320.0);
    utilities.remove();
    assert_eq!(group.get_bounding_client_rect().width(), 192.0);
    defaults.remove();
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn empty_slots_have_intrinsic_width_without_optional_css() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    host.set_attribute("style", "width:96px").unwrap();
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let mount = app.child(InputOtp::new(4).display_slots()).mount().unwrap();
    let container = mount
        .root()
        .query_selector("[data-slot=input-otp-container]")
        .unwrap()
        .unwrap();
    assert_eq!(container.get_bounding_client_rect().width(), 128.0);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn host_class_can_size_the_projected_container() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let mount = app
        .child(InputOtp::new(4).display_slots().class("compact-otp"))
        .child(InputOtp::new(4).large(true).class("large-otp"))
        .child(InputOtp::new(4).display_slots().class("w-24 regular-width"))
        .child(InputOtp::new(4).large(true).class("w-24 large-width"))
        .child(
            InputOtp::new(4)
                .display_slots()
                .class("md:w-24 responsive-otp"),
        )
        .child(
            InputOtp::new(4)
                .large(true)
                .class("md:w-24 responsive-large"),
        )
        .mount()
        .unwrap();
    let container = mount
        .root()
        .query_selector(".compact-otp")
        .unwrap()
        .unwrap();
    let large = mount.root().query_selector(".large-otp").unwrap().unwrap();
    let style = document().create_element("style").unwrap();
    document().head().unwrap().append_child(&style).unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    assert_eq!(container.get_bounding_client_rect().width(), 128.0);
    assert_eq!(large.get_bounding_client_rect().width(), 176.0);
    let responsive = mount
        .root()
        .query_selector(".responsive-otp")
        .unwrap()
        .unwrap();
    let responsive_large = mount
        .root()
        .query_selector(".responsive-large")
        .unwrap()
        .unwrap();
    for (breakpoint, regular_px, large_px) in [(100000, 128.0, 176.0), (1, 96.0, 96.0)] {
        style.set_text_content(Some(&format!(
            r"{} @media (min-width: {breakpoint}px) {{ .md\:w-24 {{ width: 96px }} }} .w-32 {{ width: 128px }} .w-44 {{ width: 176px }}",
            mikui_web::DEFAULT_COMPONENT_CSS
        )));
        assert_eq!(responsive.get_bounding_client_rect().width(), regular_px);
        assert_eq!(
            responsive_large.get_bounding_client_rect().width(),
            large_px
        );
    }
    for defaults in ["", mikui_web::DEFAULT_COMPONENT_CSS] {
        style.set_text_content(Some(&format!(
            "{defaults} .w-24 {{ width: 96px }} .w-32 {{ width: 128px }} .w-44 {{ width: 176px }}"
        )));
        for selector in [".regular-width", ".large-width"] {
            let item = mount.root().query_selector(selector).unwrap().unwrap();
            assert_eq!(item.get_bounding_client_rect().width(), 96.0);
        }
        for width in [96, 192] {
            style.set_text_content(Some(&format!(
                "{defaults} .compact-otp, .large-otp {{ width: {width}px }}"
            )));
            for element in [&container, &large] {
                assert_eq!(element.get_bounding_client_rect().width(), f64::from(width));
            }
        }
    }
    style.remove();
    drop(mount);
    host.remove();
}
