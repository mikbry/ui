#![cfg(target_arch = "wasm32")]

use mikui_core::components::Mikui as CoreMikui;
use mikui_core::components::{Button, InputGroup, InputGroupAlign, TextField, Textarea, View};
use mikui_runtime::{AppTree, Direction, NodeId, NodeKind};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use mikui_web::{DomMount, Mikui};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::{closure::Closure, JsCast};
use wasm_bindgen_test::*;
use web_sys::{Element, Event, HtmlTextAreaElement};

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn native_group_textarea_grows_with_text_and_shrinks_when_cleared() {
    let doc = document();
    let host = doc.create_element("div").unwrap();
    host.set_id("app");
    doc.body().unwrap().append_child(&host).unwrap();
    let mount = mikui_web::prelude::Mikui::new()
        .unwrap()
        .child(
            InputGroup::textarea(Textarea::new("").autosize(true).accessible_name("Message"))
                .class("w-64")
                .action(InputGroupAlign::BlockEnd, Button::new("Send")),
        )
        .child(
            TextField::new("")
                .id("server")
                .accessible_name("Server URL"),
        )
        .mount()
        .unwrap();
    let area: HtmlTextAreaElement = mount
        .root()
        .query_selector("textarea")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    let footer = mount.root().query_selector("button").unwrap().unwrap();
    assert_eq!(area.get_attribute("aria-label").as_deref(), Some("Message"));
    let input = mount.root().query_selector("#server").unwrap().unwrap();
    assert_eq!(
        input.get_attribute("aria-label").as_deref(),
        Some("Server URL")
    );
    let initial = area.get_bounding_client_rect().height();
    let initial_footer = footer.get_bounding_client_rect().top();
    assert_eq!(
        area.style().get_property_value("field-sizing").unwrap(),
        "content"
    );
    assert_eq!(initial, 64.0);
    area.set_value("One\nTwo\nThree\nFour\nFive\nSix");
    area.dispatch_event(&Event::new("input").unwrap()).unwrap();
    assert!(area.get_bounding_client_rect().height() > initial + 30.0);
    assert!(footer.get_bounding_client_rect().top() > initial_footer + 30.0);
    area.set_value("");
    area.dispatch_event(&Event::new("input").unwrap()).unwrap();
    assert_eq!(area.get_bounding_client_rect().height(), initial);
    assert_eq!(footer.get_bounding_client_rect().top(), initial_footer);
    drop(mount);
    host.remove();
}

#[cfg(feature = "webgpu")]
#[wasm_bindgen_test]
async fn canvas_projects_the_focused_editor_name_and_restores_the_original_label() {
    use mikui_core::components::Mikui;
    use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
    use web_sys::{HtmlCanvasElement, KeyboardEvent, KeyboardEventInit};

    let doc = document();
    let canvas: HtmlCanvasElement = doc.create_element("canvas").unwrap().dyn_into().unwrap();
    canvas.style().set_css_text("width:390px;height:220px");
    canvas
        .set_attribute("aria-label", "Editor preview")
        .unwrap();
    doc.body().unwrap().append_child(&canvas).unwrap();
    let app = Mikui::new()
        .child(TextField::new("").accessible_name("Server URL"))
        .child(Textarea::new("").accessible_name("Message"))
        .child(Button::new("After").on_press(|| {}));
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        app,
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let tab = || {
        let options = KeyboardEventInit::new();
        options.set_key("Tab");
        options.set_cancelable(true);
        let event = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &options).unwrap();
        assert!(!canvas.dispatch_event(&event).unwrap());
    };
    // The focused editor is named by its text proxy, never by the canvas too.
    let expect = |tag: &str, name: &str| {
        let proxy = doc.active_element().unwrap();
        assert_eq!(proxy.tag_name(), tag);
        assert_eq!(proxy.get_attribute("aria-label").as_deref(), Some(name));
        assert!(!canvas.has_attribute("role"));
        assert_eq!(
            canvas.get_attribute("aria-label").as_deref(),
            Some("Editor preview")
        );
    };
    canvas.focus().unwrap();
    expect("INPUT", "Server URL");
    tab();
    expect("TEXTAREA", "Message");
    tab();
    assert_eq!(doc.active_element().as_ref(), Some(canvas.as_ref()));
    assert_eq!(
        canvas.get_attribute("aria-label").as_deref(),
        Some("Editor preview")
    );
    assert!(!canvas.has_attribute("role"));
    drop(handle);
    canvas.remove();
}

type Seen = std::rc::Rc<std::cell::RefCell<Vec<String>>>;

fn reporting(seen: &Seen) -> Textarea {
    let seen = seen.clone();
    Textarea::new("").on_change(move |text| seen.borrow_mut().push(text))
}

/// Two textareas, with the tree that the test writes to as a program does.
fn direction(rtl: bool) -> Direction {
    if rtl {
        Direction::Rtl
    } else {
        Direction::Ltr
    }
}

fn render_pair(seen: &[Seen; 2], rtl: bool) -> Rendered {
    let app = CoreMikui::new().child(
        View::new()
            .direction(direction(rtl))
            .child(reporting(&seen[0]))
            .child(reporting(&seen[1])),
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
    let ids = {
        let tree = owner.borrow();
        let view = tree.get(tree.root()).unwrap().children[0];
        let children = &tree.get(view).unwrap().children;
        [children[0], children[1]]
    };
    let found = root.query_selector_all("textarea").unwrap();
    let areas = [0, 1].map(|i| found.item(i).unwrap().dyn_into().unwrap());
    Rendered {
        root,
        owner,
        ids,
        areas,
    }
}

struct Rendered {
    root: Element,
    owner: Rc<RefCell<AppTree>>,
    ids: [NodeId; 2],
    areas: [HtmlTextAreaElement; 2],
}

fn shown(tree: &AppTree, id: NodeId) -> String {
    match &tree.get(id).unwrap().kind {
        NodeKind::Custom { props, .. } => props["value"].as_str().unwrap().to_owned(),
        other => panic!("not a textarea: {other:?}"),
    }
}

fn hold(owner: &Rc<RefCell<AppTree>>, id: NodeId, text: &str) {
    let mut tree = owner.borrow_mut();
    let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
        panic!("not a textarea");
    };
    let mut props = props.clone();
    props["value"] = text.into();
    props["caret"] = text.len().into();
    tree.set_custom_props(id, &props);
}

fn dispatch(area: &HtmlTextAreaElement, name: &str) {
    area.dispatch_event(&Event::new(name).unwrap()).unwrap();
}

fn type_text(area: &HtmlTextAreaElement, text: &str) {
    area.set_value(text);
    dispatch(area, "input");
}

#[wasm_bindgen_test]
fn a_textarea_reports_each_change_once() {
    let seen: [Seen; 2] = Default::default();
    let pair = render_pair(&seen, false);
    let area = &pair.areas[0];
    area.focus().unwrap();
    type_text(area, "a\nb");
    area.set_selection_range(0, 0).unwrap();
    for name in ["selectionchange", "keyup", "mouseup", "input"] {
        dispatch(area, name);
    }
    area.blur().unwrap();
    assert_eq!(*seen[0].borrow(), ["a\nb"]);
    assert!(seen[1].borrow().is_empty());
    pair.root.remove();
}

/// The element rewrites a program's line breaks, which is not a user's edit.
#[wasm_bindgen_test]
fn moving_the_caret_in_program_text_reports_nothing() {
    let seen: [Seen; 2] = Default::default();
    let pair = render_pair(&seen, false);
    let (area, id) = (&pair.areas[0], pair.ids[0]);
    hold(&pair.owner, id, "a\r\nb");
    area.set_value("a\r\nb");
    area.focus().unwrap();
    area.set_selection_range(2, 2).unwrap();
    dispatch(area, "selectionchange");
    assert!(seen[0].borrow().is_empty());
    let tree = pair.owner.borrow();
    assert_eq!(shown(&tree, id), "a\r\nb");
    let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
        unreachable!()
    };
    assert_eq!(props["caret"], 3);
    pair.root.remove();
}

#[wasm_bindgen_test]
fn a_held_write_follows_the_end_of_a_textarea_composition() {
    for (rtl, start, composing) in [(false, "ab", "abに"), (true, "שם", "שםל")] {
        for order in [
            &["input", "compositionend"][..],
            &["compositionend", "input"],
            &["blur"],
        ] {
            for confirmed in [false, true] {
                for held in ["host\ntext", composing] {
                    let case = format!("{order:?} confirmed: {confirmed}, held: {held}");
                    let seen: [Seen; 2] = Default::default();
                    let pair = render_pair(&seen, rtl);
                    let other = render_pair(&Default::default(), rtl);
                    let (area, id) = (&pair.areas[0], pair.ids[0]);
                    area.focus().unwrap();
                    type_text(area, start);
                    seen[0].borrow_mut().clear();
                    dispatch(area, "compositionstart");
                    type_text(area, composing);
                    hold(&pair.owner, id, held);
                    assert_eq!(shown(&pair.owner.borrow(), id), composing, "{case}");

                    area.set_value(if confirmed { composing } else { start });
                    for &name in order {
                        if name == "blur" {
                            area.blur().unwrap();
                        } else {
                            dispatch(area, name);
                        }
                    }
                    dispatch(area, "compositionend");
                    dispatch(area, "input");

                    let expected = if confirmed { composing } else { held };
                    assert_eq!(area.value(), expected, "{case}");
                    assert_eq!(shown(&pair.owner.borrow(), id), expected, "{case}");
                    let reports: &[&str] = if confirmed { &[composing] } else { &[] };
                    assert_eq!(*seen[0].borrow(), reports, "{case}");
                    if !confirmed {
                        let end = held.encode_utf16().count() as u32;
                        assert_eq!(area.selection_start().unwrap(), Some(end), "{case}");
                    }
                    assert!(seen[1].borrow().is_empty());
                    assert_eq!(pair.areas[1].value(), "");
                    assert_eq!(other.areas[0].value(), "");
                    pair.root.remove();
                    other.root.remove();
                }
            }
        }
    }
}

#[wasm_bindgen_test]
fn the_mount_ends_a_textarea_composition_and_its_handler_can_borrow() {
    for confirm in [false, true] {
        let holder: Rc<RefCell<Option<Rc<DomMount>>>> = Default::default();
        let seen = Seen::default();
        let (handler_holder, handler_seen) = (holder.clone(), seen.clone());
        let host = document().create_element("div").unwrap();
        host.set_id("app");
        document().body().unwrap().append_child(&host).unwrap();
        let app = Mikui::new().unwrap();
        host.remove_attribute("id").unwrap();
        let mount = Rc::new(
            app.child(Textarea::new("").on_change(move |text| {
                let mount = handler_holder.borrow().clone().unwrap();
                assert!(mount.tree().nodes().count() > 0);
                handler_seen.borrow_mut().push(text);
            }))
            .mount()
            .unwrap(),
        );
        *holder.borrow_mut() = Some(mount.clone());
        let area: HtmlTextAreaElement = mount
            .root()
            .query_selector("textarea")
            .unwrap()
            .unwrap()
            .dyn_into()
            .unwrap();
        let id = {
            let tree = mount.tree();
            tree.get(tree.root()).unwrap().children[0]
        };
        area.focus().unwrap();
        type_text(&area, "typed");
        dispatch(&area, "compositionstart");
        type_text(&area, "typed!");
        let closed = if confirm {
            mount.confirm_text_composition(id)
        } else {
            mount.cancel_text_composition(id)
        };
        assert!(closed.unwrap());
        let expected = if confirm { "typed!" } else { "typed" };
        assert_eq!(area.value(), expected);
        dispatch(&area, "compositionend");
        dispatch(&area, "input");
        assert_eq!(shown(&mount.tree(), id), expected);
        let reports: &[&str] = if confirm {
            &["typed", "typed!"]
        } else {
            &["typed"]
        };
        assert_eq!(*seen.borrow(), reports);
        holder.borrow_mut().take();
        host.remove();
    }
}

#[wasm_bindgen_test]
fn the_mount_ends_the_browsers_composition_of_a_textarea() {
    for confirm in [false, true] {
        let seen = Seen::default();
        let host = document().create_element("div").unwrap();
        host.set_id("app");
        document().body().unwrap().append_child(&host).unwrap();
        let app = Mikui::new().unwrap();
        host.remove_attribute("id").unwrap();
        let mount = app.child(reporting(&seen)).mount().unwrap();
        let area: HtmlTextAreaElement = mount
            .root()
            .query_selector("textarea")
            .unwrap()
            .unwrap()
            .dyn_into()
            .unwrap();
        let id = {
            let tree = mount.tree();
            tree.get(tree.root()).unwrap().children[0]
        };
        area.focus().unwrap();
        type_text(&area, "typed");
        dispatch(&area, "compositionstart");
        type_text(&area, "typed!");
        seen.borrow_mut().clear();

        // An input method goes on until the element loses focus, and commits
        // then.
        let live = Rc::new(Cell::new(true));
        let (session, target) = (live.clone(), area.clone());
        let on_blur = Closure::<dyn FnMut()>::new(move || {
            if session.replace(false) {
                type_text(&target, "browser");
                dispatch(&target, "compositionend");
            }
        });
        area.add_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
            .unwrap();
        let closed = if confirm {
            mount.confirm_text_composition(id)
        } else {
            mount.cancel_text_composition(id)
        };
        assert!(closed.unwrap());
        // The next update of the same session, if it still runs.
        if live.get() {
            type_text(&area, "late");
            dispatch(&area, "compositionend");
        }
        let expected = if confirm { "typed!" } else { "typed" };
        assert_eq!(area.value(), expected);
        assert_eq!(shown(&mount.tree(), id), expected);
        let reports: &[&str] = if confirm { &["typed!"] } else { &[] };
        assert_eq!(*seen.borrow(), reports);
        assert_eq!(mount.tree().focused_text_field(), Some(id));
        assert_eq!(document().active_element().as_ref(), Some(area.as_ref()));
        host.remove();
    }
}

#[wasm_bindgen_test]
fn a_disabled_textarea_takes_only_the_last_text_of_its_composition() {
    for name in ["compositionend", "blur"] {
        for held in [false, true] {
            let seen: [Seen; 2] = Default::default();
            let pair = render_pair(&seen, false);
            let (area, id) = (&pair.areas[0], pair.ids[0]);
            area.focus().unwrap();
            type_text(area, "ab");
            seen[0].borrow_mut().clear();
            dispatch(area, "compositionstart");
            type_text(area, "abに");
            if held {
                hold(&pair.owner, id, "host");
            }
            {
                let mut tree = pair.owner.borrow_mut();
                let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
                    unreachable!()
                };
                // Only the flag: the text would count as a program's write.
                let mut props = props.clone();
                props.as_object_mut().unwrap().remove("value");
                props["disabled"] = true.into();
                tree.set_custom_props(id, &props);
            }
            area.set_attribute("disabled", "").unwrap();
            area.set_value(if held { "ab" } else { "abにほ" });
            dispatch(area, name);
            let expected = if held { "host" } else { "abにほ" };
            assert_eq!(shown(&pair.owner.borrow(), id), expected, "{name}");
            assert_eq!(area.value(), expected, "{name}");
            let reports: &[&str] = if held { &[] } else { &["abにほ"] };
            assert_eq!(*seen[0].borrow(), reports, "{name}");

            // Without a composition a disabled element is not read.
            area.set_value("ignored");
            for name in ["input", "compositionend", "blur"] {
                dispatch(area, name);
            }
            assert_eq!(shown(&pair.owner.borrow(), id), expected);
            assert_eq!(*seen[0].borrow(), reports, "{name}");
            pair.root.remove();
        }
    }
}

#[wasm_bindgen_test]
fn a_cancelled_composition_over_program_line_breaks_reports_nothing() {
    for order in [
        &["input", "compositionend"][..],
        &["compositionend", "input"],
        &["blur"],
    ] {
        for held in [None, Some("host")] {
            let case = format!("{order:?}, held: {held:?}");
            let seen: [Seen; 2] = Default::default();
            let pair = render_pair(&seen, false);
            let (area, id) = (&pair.areas[0], pair.ids[0]);
            hold(&pair.owner, id, "a\r\nb");
            area.set_value("a\r\nb");
            area.focus().unwrap();
            dispatch(area, "compositionstart");
            type_text(area, "a\nbに");
            if let Some(held) = held {
                hold(&pair.owner, id, held);
            }
            area.set_value("a\nb");
            for &name in order {
                if name == "blur" {
                    area.blur().unwrap();
                } else {
                    dispatch(area, name);
                }
            }
            assert!(seen[0].borrow().is_empty(), "{case}");
            assert_eq!(
                shown(&pair.owner.borrow(), id),
                held.unwrap_or("a\r\nb"),
                "{case}"
            );
            pair.root.remove();
        }
    }
}
