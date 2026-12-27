#![cfg(target_arch = "wasm32")]

use mikui_core::components::{input_otp::InputOtpPattern, InputOtp, View};
use mikui_runtime::{AppTree, Direction, NodeKind};
use mikui_web::render::{render_tree, WebRendererRegistry};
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

/// Two one-time-code fields, with the tree that the test writes to.
fn render_codes(
    slots: bool,
    events: &Rc<RefCell<Vec<String>>>,
    rtl: bool,
) -> (
    web_sys::Element,
    Rc<RefCell<AppTree>>,
    [HtmlInputElement; 2],
) {
    let code = |name: &'static str| {
        let (changes, completions) = (events.clone(), events.clone());
        let code = InputOtp::new(4)
            .on_complete(move || completions.borrow_mut().push(format!("complete {name}")));
        if slots {
            code.display_slots()
                .on_change(move |value| changes.borrow_mut().push(format!("{name} {value}")))
        } else {
            code
        }
    };
    let direction = if rtl { Direction::Rtl } else { Direction::Ltr };
    let app = mikui_core::components::Mikui::new().child(
        View::new()
            .direction(direction)
            .child(code("first"))
            .child(code("second")),
    );
    let (tree, _) = app.into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let root = render_tree(
        &owner.borrow(),
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    document().body().unwrap().append_child(&root).unwrap();
    let found = root.query_selector_all("input").unwrap();
    let inputs = [0, 1].map(|i| found.item(i).unwrap().dyn_into().unwrap());
    (root, owner, inputs)
}

fn dispatch(input: &HtmlInputElement, name: &str) {
    input.dispatch_event(&Event::new(name).unwrap()).unwrap();
}

const ENDS: [&[&str]; 3] = [
    &["input", "compositionend"],
    &["compositionend", "input"],
    &["blur"],
];

/// End a composition with `text` in the input.
fn end(input: &HtmlInputElement, text: &str, order: &[&str]) {
    input.set_value(text);
    for &name in order {
        if name == "blur" {
            input.blur().unwrap();
        } else {
            dispatch(input, name);
        }
    }
}

#[wasm_bindgen_test]
fn a_composing_one_time_code_is_filtered_only_after_the_end() {
    for (slots, rtl) in [(false, false), (false, true), (true, false), (true, true)] {
        for order in ENDS {
            let events = Rc::new(RefCell::new(Vec::new()));
            let (root, _owner, [input, other]) = render_codes(slots, &events, rtl);
            let elsewhere = Rc::new(RefCell::new(Vec::new()));
            let (second_root, _second, [untouched, _]) = render_codes(slots, &elsewhere, rtl);
            input.focus().unwrap();
            dispatch(&input, "compositionstart");
            native_edit(&input, "1a2", 3);
            assert_eq!(input.value(), "1a2", "slots: {slots}, {order:?}");
            assert!(events.borrow().is_empty());

            end(&input, "12a34", order);
            dispatch(&input, "compositionend");
            dispatch(&input, "input");
            assert_eq!(input.value(), if slots { "" } else { "1234" });
            assert_eq!(other.value(), "");
            // The view's slots reject a code that does not match its pattern.
            if slots {
                assert!(events.borrow().is_empty());
                input.focus().unwrap();
                dispatch(&input, "compositionstart");
                native_edit(&input, "1234", 4);
                assert!(events.borrow().is_empty());
                end(&input, "1234", order);
                dispatch(&input, "input");
                assert_eq!(input.value(), "1234");
                assert_eq!(*events.borrow(), ["first 1234", "complete first"]);
            } else {
                assert_eq!(*events.borrow(), ["complete first"]);
            }
            assert_eq!(untouched.value(), "");
            assert!(elsewhere.borrow().is_empty());
            root.remove();
            second_root.remove();
        }
    }
}

#[wasm_bindgen_test]
fn a_program_code_during_a_composition_waits_for_a_cancelled_end() {
    for slots in [false, true] {
        for order in ENDS {
            for confirmed in [false, true] {
                let case = format!("slots: {slots}, {order:?}, confirmed: {confirmed}");
                let events = Rc::new(RefCell::new(Vec::new()));
                let (root, owner, [input, other]) = render_codes(slots, &events, confirmed);
                input.focus().unwrap();
                dispatch(&input, "compositionstart");
                native_edit(&input, "1", 1);
                {
                    let mut tree = owner.borrow_mut();
                    let view = tree.get(tree.root()).unwrap().children[0];
                    let code = tree.get(view).unwrap().children[0];
                    if slots {
                        let field = tree
                            .nodes()
                            .find(|node| matches!(node.kind, NodeKind::TextField(_)))
                            .unwrap()
                            .id;
                        tree.set_text_field_value(field, "99", 2, None);
                    } else {
                        let NodeKind::Custom { props, .. } = &tree.get(code).unwrap().kind else {
                            panic!("expected a code");
                        };
                        let mut props = props.clone();
                        props["value"] = "99".into();
                        tree.set_custom_props(code, &props);
                    }
                }
                assert_eq!(input.value(), "1", "{case}");
                end(&input, if confirmed { "12" } else { "" }, order);
                dispatch(&input, "input");
                let expected = if confirmed { "12" } else { "99" };
                assert_eq!(input.value(), expected, "{case}");
                assert_eq!(other.value(), "");
                // A cancelled end shows the program's code without a report.
                let reports: &[&str] = match (slots, confirmed) {
                    (true, true) => &["first 12"],
                    _ => &[],
                };
                assert_eq!(*events.borrow(), reports, "{case}");
                if slots {
                    let shown = root.query_selector("[data-slot=input-otp-container]");
                    let shown = shown.unwrap().unwrap().text_content();
                    // Without the caret of the active slot.
                    let shown = shown.map(|shown| shown.replace('│', ""));
                    assert_eq!(shown.as_deref(), Some(expected), "{case}");
                    // The next edit is the user's.
                    input.focus().unwrap();
                    native_edit(&input, "1234", 4);
                    assert_eq!(events.borrow()[reports.len()], "first 1234", "{case}");
                }
                root.remove();
            }
        }
    }
}

#[wasm_bindgen_test]
fn a_one_time_code_completes_against_the_start_of_its_composition() {
    // The code at the start, the program's during the composition, the
    // confirmed one, and whether that completes it.
    let cases = [
        ("1", "1234", "1234", true),
        ("1", "99", "1234", true),
        ("1234", "12", "1234", false),
        ("1234", "12", "5678", false),
    ];
    for slots in [false, true] {
        for order in ENDS {
            for (rtl, (start, program, confirmed, completes)) in cases
                .into_iter()
                .flat_map(|case| [(false, case), (true, case)])
            {
                let case = format!("slots: {slots}, {order:?}, {start} {program} {confirmed}");
                let events = Rc::new(RefCell::new(Vec::new()));
                let (root, owner, [input, _]) = render_codes(slots, &events, rtl);
                input.focus().unwrap();
                native_edit(&input, start, start.len() as u32);
                events.borrow_mut().clear();
                dispatch(&input, "compositionstart");
                {
                    let mut tree = owner.borrow_mut();
                    let view = tree.get(tree.root()).unwrap().children[0];
                    let code = tree.get(view).unwrap().children[0];
                    if slots {
                        let field = tree
                            .nodes()
                            .find(|node| matches!(node.kind, NodeKind::TextField(_)))
                            .unwrap()
                            .id;
                        tree.set_text_field_value(field, program, program.len(), None);
                    } else {
                        let NodeKind::Custom { props, .. } = &tree.get(code).unwrap().kind else {
                            panic!("expected a code");
                        };
                        let mut props = props.clone();
                        props["value"] = program.into();
                        tree.set_custom_props(code, &props);
                    }
                }
                end(&input, confirmed, order);
                dispatch(&input, "input");
                // The start text again is a cancelled composition.
                let cancelled = confirmed == start;
                let expected = if cancelled { program } else { confirmed };
                assert_eq!(input.value(), expected, "{case}");
                let mut reports = Vec::new();
                if slots && !cancelled {
                    reports.push(format!("first {confirmed}"));
                }
                if completes {
                    reports.push("complete first".to_owned());
                }
                assert_eq!(*events.borrow(), reports, "{case}");
                root.remove();
            }
        }
    }
}

/// A mounted one-time code, its input, and the ids a caller can have.
fn mount_code(
    slots: bool,
    rtl: bool,
    events: &Rc<RefCell<Vec<String>>>,
) -> (
    web_sys::Element,
    mikui_web::DomMount,
    HtmlInputElement,
    Vec<mikui_runtime::NodeId>,
) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let (changes, completions) = (events.clone(), events.clone());
    let code =
        InputOtp::new(4).on_complete(move || completions.borrow_mut().push("complete".to_owned()));
    let code = if slots {
        code.display_slots()
            .on_change(move |value| changes.borrow_mut().push(format!("change {value}")))
    } else {
        code
    };
    let direction = if rtl { Direction::Rtl } else { Direction::Ltr };
    let mount = app
        .child(View::new().direction(direction).child(code))
        .mount()
        .unwrap();
    let ids = {
        let tree = mount.tree();
        let view = tree.get(tree.root()).unwrap().children[0];
        let mut ids = vec![tree.get(view).unwrap().children[0]];
        ids.extend(
            tree.nodes()
                .find(|node| matches!(node.kind, NodeKind::TextField(_)))
                .map(|node| node.id),
        );
        ids
    };
    let input = mount.root().query_selector("input").unwrap().unwrap();
    (host, mount, input.dyn_into().unwrap(), ids)
}

#[wasm_bindgen_test]
fn the_mount_confirms_and_cancels_a_one_time_code() {
    for (slots, rtl) in [(false, false), (false, true), (true, false), (true, true)] {
        for confirm in [true, false] {
            for which in 0..if slots { 2 } else { 1 } {
                let case = format!("slots: {slots}, rtl: {rtl}, confirm: {confirm}, id {which}");
                let events = Rc::new(RefCell::new(Vec::new()));
                let (host, mount, input, ids) = mount_code(slots, rtl, &events);
                let id = ids[which];
                let close = || {
                    if confirm {
                        mount.confirm_text_composition(id).unwrap()
                    } else {
                        mount.cancel_text_composition(id).unwrap()
                    }
                };
                input.focus().unwrap();
                native_edit(&input, "1", 1);
                assert!(!close(), "{case}");
                events.borrow_mut().clear();
                dispatch(&input, "compositionstart");
                native_edit(&input, "1234", 4);
                assert!(ids.iter().all(|&id| mount.is_composing(id)), "{case}");
                // The input method commits when the element loses focus.
                let live = Rc::new(std::cell::Cell::new(true));
                let (session, target) = (live.clone(), input.clone());
                let on_blur = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
                    if session.replace(false) {
                        native_edit(&target, "9999", 4);
                        dispatch(&target, "compositionend");
                    }
                });
                input
                    .add_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
                    .unwrap();
                assert!(close(), "{case}");
                assert!(!close(), "{case}");
                assert!(!ids.iter().any(|&id| mount.is_composing(id)), "{case}");
                assert!(!live.get(), "the browser's composition ends: {case}");
                let shown = if confirm { "1234" } else { "1" };
                let mut reports = Vec::new();
                if confirm {
                    if slots {
                        reports.push("change 1234".to_owned());
                    }
                    reports.push("complete".to_owned());
                }
                assert_eq!(input.value(), shown, "{case}");
                assert_eq!(*events.borrow(), reports, "{case}");
                assert_eq!(
                    document().active_element().as_ref(),
                    Some(input.as_ref()),
                    "{case}"
                );
                // Late events of the same composition change nothing.
                dispatch(&input, "compositionend");
                dispatch(&input, "input");
                assert_eq!(input.value(), shown, "{case}");
                assert_eq!(*events.borrow(), reports, "{case}");
                drop(mount);
                host.remove();
            }
        }
    }
}

#[wasm_bindgen_test]
fn a_held_one_time_code_shows_when_the_users_text_is_the_start_again() {
    for slots in [false, true] {
        for order in ENDS {
            for (ended, held) in [("12-", true), ("12あ", true), ("12-", false)] {
                let case = format!("slots: {slots}, {order:?}, {ended}, held: {held}");
                let events = Rc::new(RefCell::new(Vec::new()));
                let (root, owner, [input, _]) = render_codes(slots, &events, false);
                input.focus().unwrap();
                native_edit(&input, "12", 2);
                events.borrow_mut().clear();
                dispatch(&input, "compositionstart");
                native_edit(&input, ended, ended.len() as u32);
                if held {
                    let mut tree = owner.borrow_mut();
                    let view = tree.get(tree.root()).unwrap().children[0];
                    let code = tree.get(view).unwrap().children[0];
                    if slots {
                        let field = tree
                            .nodes()
                            .find(|node| matches!(node.kind, NodeKind::TextField(_)))
                            .unwrap()
                            .id;
                        tree.set_text_field_value(field, "5678", 4, None);
                    } else {
                        let NodeKind::Custom { props, .. } = &tree.get(code).unwrap().kind else {
                            panic!("expected a code");
                        };
                        let mut props = props.clone();
                        props["value"] = "5678".into();
                        tree.set_custom_props(code, &props);
                    }
                }
                end(&input, ended, order);
                dispatch(&input, "input");
                let expected = if held { "5678" } else { "12" };
                assert_eq!(input.value(), expected, "{case}");
                assert!(events.borrow().is_empty(), "{case}");
                root.remove();
            }
        }
    }
}

/// Call the mount again from the `blur` that ends a composition, and keep
/// what it answered and whether it said that the control composes.
type Nested = Rc<RefCell<Vec<(Result<bool, mikui_web::DomUpdateError>, bool)>>>;

fn close_from_blur(
    mount: &Rc<mikui_web::DomMount>,
    input: &HtmlInputElement,
    id: mikui_runtime::NodeId,
    confirm: bool,
) -> Nested {
    let nested = Nested::default();
    let (inner, seen) = (Rc::clone(mount), Rc::clone(&nested));
    let on_blur = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
        let composing = inner.is_composing(id);
        let closed = if confirm {
            inner.confirm_text_composition(id)
        } else {
            inner.cancel_text_composition(id)
        };
        seen.borrow_mut().push((closed, composing));
    });
    input
        .add_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
        .unwrap();
    on_blur.forget();
    nested
}

#[wasm_bindgen_test]
fn closing_a_one_time_code_again_from_blur_does_nothing() {
    for (slots, confirm, again) in [false, true].into_iter().flat_map(|slots| {
        [(true, true), (true, false), (false, true), (false, false)]
            .map(|(confirm, again)| (slots, confirm, again))
    }) {
        let case = format!("slots: {slots}, confirm: {confirm}, again: {again}");
        let events = Rc::new(RefCell::new(Vec::new()));
        let (host, mount, input, ids) = mount_code(slots, false, &events);
        let (mount, id) = (Rc::new(mount), ids[0]);
        input.focus().unwrap();
        native_edit(&input, "1", 1);
        events.borrow_mut().clear();
        dispatch(&input, "compositionstart");
        native_edit(&input, "1234", 4);
        let nested = close_from_blur(&mount, &input, id, again);
        let closed = if confirm {
            mount.confirm_text_composition(id)
        } else {
            mount.cancel_text_composition(id)
        };
        assert!(closed.unwrap(), "{case}");
        {
            let nested = nested.borrow();
            let [(answer, composing)] = nested.as_slice() else {
                panic!("one blur: {case}");
            };
            assert!(!composing, "{case}");
            // The projected editor's tree is borrowed while it closes.
            if slots {
                assert!(
                    matches!(answer, Err(mikui_web::DomUpdateError::Busy)),
                    "{case}: {answer:?}"
                );
            } else {
                assert!(matches!(answer, Ok(false)), "{case}: {answer:?}");
            }
        }
        let shown = if confirm { "1234" } else { "1" };
        let mut reports = Vec::new();
        if confirm {
            if slots {
                reports.push("change 1234".to_owned());
            }
            reports.push("complete".to_owned());
        }
        assert_eq!(input.value(), shown, "{case}");
        assert_eq!(*events.borrow(), reports, "{case}");
        let tree = mount.tree();
        let model = tree.nodes().find_map(|node| match &node.kind {
            NodeKind::TextField(field) => Some(field.value.clone()),
            NodeKind::Custom { type_name, props } if type_name == "input_otp" => {
                props["value"].as_str().map(str::to_owned)
            }
            _ => None,
        });
        assert_eq!(model.as_deref(), Some(shown), "{case}");
        host.remove();
    }
}

/// Make the native `blur` throw for elements marked `data-fail-blur`, for
/// controls that are mounted afterwards. Returns what undoes it.
fn fail_marked_blurs() -> js_sys::Function {
    js_sys::Function::new_no_args(
        "const prototype = HTMLElement.prototype, blur = prototype.blur;
         prototype.blur = function () {
             if (this.dataset.failBlur) throw new Error('blur');
             return blur.call(this);
         };
         return () => { prototype.blur = blur; };",
    )
    .call0(&wasm_bindgen::JsValue::NULL)
    .unwrap()
    .unchecked_into()
}

#[wasm_bindgen_test]
fn a_one_time_code_whose_close_fails_is_not_left_composing() {
    for confirm in [true, false] {
        let restore = fail_marked_blurs();
        let events = Rc::new(RefCell::new(Vec::new()));
        let (host, mount, input, ids) = mount_code(false, false, &events);
        restore.call0(&wasm_bindgen::JsValue::NULL).unwrap();
        input.focus().unwrap();
        native_edit(&input, "1", 1);
        events.borrow_mut().clear();
        dispatch(&input, "compositionstart");
        native_edit(&input, "1234", 4);
        input.set_attribute("data-fail-blur", "true").unwrap();
        let closed = if confirm {
            mount.confirm_text_composition(ids[0])
        } else {
            mount.cancel_text_composition(ids[0])
        };
        assert!(closed.is_err(), "confirm: {confirm}");
        assert!(!mount.is_composing(ids[0]), "confirm: {confirm}");
        assert_eq!(input.value(), if confirm { "1234" } else { "1" });
        let reports: &[&str] = if confirm { &["complete"] } else { &[] };
        assert_eq!(*events.borrow(), reports);
        // The next edit reaches the model.
        native_edit(&input, "12a", 3);
        assert_eq!(input.value(), "12", "confirm: {confirm}");
        host.remove();
    }
}
