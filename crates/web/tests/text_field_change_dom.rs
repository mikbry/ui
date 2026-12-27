#![cfg(target_arch = "wasm32")]
//! `TextField::on_change` through a real `<input>`.

use mikui_core::components::{Textarea, View};
use mikui_runtime::{Direction, NodeId, NodeKind};
use mikui_web::prelude::*;
use mikui_web::render::{render_tree, WebRendererRegistry};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{closure::Closure, JsCast};
use wasm_bindgen_test::*;
use web_sys::{Element, Event, HtmlElement, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

type Seen = Rc<RefCell<Vec<String>>>;

fn host_app() -> (Element, Mikui) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    (host, app)
}

fn field(seen: &Seen) -> TextField {
    let seen = seen.clone();
    TextField::new("").on_change(move |text| seen.borrow_mut().push(text))
}

fn field_id(mount: &DomMount) -> NodeId {
    mount
        .tree()
        .nodes()
        .find(|node| matches!(node.kind, NodeKind::TextField(_)))
        .unwrap()
        .id
}

fn value(mount: &DomMount, id: NodeId) -> String {
    match &mount.tree().get(id).unwrap().kind {
        NodeKind::TextField(props) => props.value.clone(),
        other => panic!("not a TextField: {other:?}"),
    }
}

fn input(mount: &DomMount) -> HtmlInputElement {
    mount
        .root()
        .query_selector("input")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap()
}

fn dispatch(input: &HtmlInputElement, name: &str) {
    input.dispatch_event(&Event::new(name).unwrap()).unwrap();
}

fn type_text(input: &HtmlInputElement, text: &str) {
    input.set_value(text);
    dispatch(input, "input");
}

#[wasm_bindgen_test]
fn an_input_event_reports_once() {
    let seen = Seen::default();
    let (host, app) = host_app();
    let mount = app.child(field(&seen)).mount().unwrap();
    let editor = input(&mount);
    editor.focus().unwrap();
    type_text(&editor, "a");
    assert_eq!(*seen.borrow(), ["a"]);
    editor.set_selection_range(0, 0).unwrap();
    for name in ["selectionchange", "keyup", "mouseup", "input"] {
        dispatch(&editor, name);
    }
    editor.blur().unwrap();
    assert_eq!(*seen.borrow(), ["a"]);
    host.remove();
}

/// Compose "にほ" over "a", up to the point where the browser ends it.
fn compose(editor: &HtmlInputElement, seen: &Seen) {
    editor.focus().unwrap();
    type_text(editor, "a");
    seen.borrow_mut().clear();
    dispatch(editor, "compositionstart");
    // A caret inside a surrogate pair, which is moved outside a composition.
    type_text(editor, "a😀");
    editor.set_selection_range(2, 2).unwrap();
    for name in ["selectionchange", "keyup"] {
        dispatch(editor, name);
    }
    assert_eq!(editor.value(), "a😀");
    assert_eq!(editor.selection_start().unwrap(), Some(2));
    assert_eq!(editor.selection_end().unwrap(), Some(2));
    type_text(editor, "aに");
    assert!(seen.borrow().is_empty());
}

#[wasm_bindgen_test]
fn a_composition_reports_once_in_either_event_order() {
    for input_first in [true, false] {
        let seen = Seen::default();
        let (host, app) = host_app();
        let mount = app.child(field(&seen)).mount().unwrap();
        let editor = input(&mount);
        compose(&editor, &seen);
        editor.set_value("aにほ");
        let order = if input_first {
            ["input", "compositionend"]
        } else {
            ["compositionend", "input"]
        };
        for name in order {
            dispatch(&editor, name);
        }
        assert_eq!(*seen.borrow(), ["aにほ"], "input first: {input_first}");
        type_text(&editor, "aにほ!");
        assert_eq!(*seen.borrow(), ["aにほ", "aにほ!"]);
        host.remove();
    }
}

#[wasm_bindgen_test]
fn a_blur_ends_a_composition_that_got_no_compositionend() {
    let seen = Seen::default();
    let (host, app) = host_app();
    let mount = app.child(field(&seen)).mount().unwrap();
    let editor = input(&mount);
    compose(&editor, &seen);
    editor.blur().unwrap();
    assert_eq!(*seen.borrow(), ["aに"]);
    // A late end has nothing left to report.
    dispatch(&editor, "compositionend");
    assert_eq!(*seen.borrow(), ["aに"]);
    host.remove();
}

#[wasm_bindgen_test]
fn a_cancelled_composition_reports_nothing() {
    let seen = Seen::default();
    let (host, app) = host_app();
    let mount = app.child(field(&seen)).mount().unwrap();
    let editor = input(&mount);
    compose(&editor, &seen);
    type_text(&editor, "a");
    dispatch(&editor, "compositionend");
    assert!(seen.borrow().is_empty());
    host.remove();
}

#[wasm_bindgen_test]
fn a_program_write_through_the_mount_reports_nothing() {
    let seen = Seen::default();
    let (host, app) = host_app();
    let mount = app.child(field(&seen)).mount().unwrap();
    let id = field_id(&mount);
    let editor = input(&mount);
    editor.focus().unwrap();
    assert!(mount.set_text_field_state(id, "host", "", false).unwrap());
    dispatch(&editor, "input");
    assert!(seen.borrow().is_empty());
    host.remove();
}

/// A handler that reads the tree and updates the mount.
fn borrowing_field(holder: &Rc<RefCell<Option<Rc<DomMount>>>>, seen: &Seen) -> TextField {
    let (holder, seen) = (holder.clone(), seen.clone());
    TextField::new("").on_change(move |text| {
        let mount = holder.borrow().clone().unwrap();
        let echo = mount
            .tree()
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::Text(_)))
            .unwrap()
            .id;
        mount.set_text(echo, &text).unwrap();
        seen.borrow_mut().push(text);
    })
}

#[wasm_bindgen_test]
fn a_handler_can_borrow_the_tree_and_update_the_mount() {
    let holder: Rc<RefCell<Option<Rc<DomMount>>>> = Default::default();
    let seen = Seen::default();
    let (host, app) = host_app();
    let mount = Rc::new(
        app.child(
            View::new()
                .child(borrowing_field(&holder, &seen))
                .child(Text::new("echo")),
        )
        .mount()
        .unwrap(),
    );
    *holder.borrow_mut() = Some(mount.clone());
    let editor = input(&mount);
    editor.focus().unwrap();
    type_text(&editor, "typed");
    assert_eq!(*seen.borrow(), ["typed"]);
    assert!(mount.root().text_content().unwrap().contains("typed"));

    // A retained update that blurs a composing field reports after it.
    dispatch(&editor, "compositionstart");
    type_text(&editor, "typed!");
    let id = field_id(&mount);
    assert!(mount.set_text_field_state(id, "typed!", "", true).unwrap());
    assert_eq!(*seen.borrow(), ["typed", "typed!"]);
    assert_eq!(value(&mount, id), "typed!");
    holder.borrow_mut().take();
    host.remove();
}

#[wasm_bindgen_test]
fn an_inserted_field_keeps_its_handler() {
    let seen = Seen::default();
    let (host, app) = host_app();
    let mount = app.child(View::new()).mount().unwrap();
    let parent = {
        let tree = mount.tree();
        tree.get(tree.root()).unwrap().children[0]
    };
    let id = mount.insert_child(parent, None, field(&seen)).unwrap();
    let editor = input(&mount);
    type_text(&editor, "new");
    assert_eq!(*seen.borrow(), ["new"]);
    let action = mount.tree().text_change_action(id).unwrap();
    mount.remove_child(parent, id).unwrap();
    assert!(!mount.tree().actions().contains(action));
    host.remove();
}

/// How a browser can end a composition.
#[derive(Clone, Copy, Debug)]
enum End {
    InputFirst,
    EndFirst,
    Blur,
}

fn end(editor: &HtmlInputElement, text: &str, how: End) {
    editor.set_value(text);
    match how {
        End::InputFirst => {
            dispatch(editor, "input");
            dispatch(editor, "compositionend");
        }
        End::EndFirst => {
            dispatch(editor, "compositionend");
            dispatch(editor, "input");
        }
        End::Blur => editor.blur().unwrap(),
    }
}

/// Two fields in one mount, in the given direction.
struct Pair {
    host: Element,
    mount: DomMount,
    view: NodeId,
    ids: [NodeId; 2],
    inputs: [HtmlInputElement; 2],
    seen: [Seen; 2],
}

impl Pair {
    fn new(rtl: bool) -> Self {
        let seen: [Seen; 2] = Default::default();
        let (host, app) = host_app();
        let mount = app
            .child(View::new().child(field(&seen[0])).child(field(&seen[1])))
            .mount()
            .unwrap();
        let (view, ids) = {
            let tree = mount.tree();
            let view = tree.get(tree.root()).unwrap().children[0];
            let children = &tree.get(view).unwrap().children;
            (view, [children[0], children[1]])
        };
        if rtl {
            mount.set_direction(view, Some(Direction::Rtl)).unwrap();
        }
        let found = mount.root().query_selector_all("input").unwrap();
        let inputs = [0, 1].map(|i| found.item(i).unwrap().dyn_into().unwrap());
        Self {
            host,
            mount,
            view,
            ids,
            inputs,
            seen,
        }
    }

    /// Type the start text, then compose one more character after it.
    fn compose(&self, start: &str, composing: &str) {
        let editor = &self.inputs[0];
        editor.focus().unwrap();
        type_text(editor, start);
        self.seen[0].borrow_mut().clear();
        dispatch(editor, "compositionstart");
        type_text(editor, composing);
    }

    fn write(&self, text: &str, disabled: bool) -> bool {
        self.mount
            .set_text_field_state(self.ids[0], text, "", disabled)
            .unwrap()
    }

    fn assert_shows(&self, text: &str) {
        assert_eq!(self.inputs[0].value(), text);
        assert_eq!(value(&self.mount, self.ids[0]), text);
    }

    fn assert_untouched(&self) {
        assert_eq!(self.inputs[1].value(), "");
        assert_eq!(value(&self.mount, self.ids[1]), "");
        assert!(self.seen[1].borrow().is_empty());
    }
}

const TEXTS: [(bool, &str, &str); 2] = [(false, "ab", "abに"), (true, "שם", "שםל")];

#[wasm_bindgen_test]
fn a_held_write_follows_the_end_of_the_composition() {
    for (rtl, start, composing) in TEXTS {
        for how in [End::InputFirst, End::EndFirst, End::Blur] {
            for confirmed in [false, true] {
                for held in ["host text", composing] {
                    let case = format!("{how:?} confirmed: {confirmed}, held: {held}, rtl: {rtl}");
                    let pair = Pair::new(rtl);
                    let other = Pair::new(rtl);
                    pair.compose(start, composing);
                    let editor = &pair.inputs[0];
                    editor
                        .set_selection_range_with_direction(0, 1, "backward")
                        .unwrap();
                    assert!(!pair.write(held, false), "{case}");
                    pair.assert_shows(composing);

                    let typed = if confirmed { composing } else { start };
                    end(editor, typed, how);
                    // A late end has nothing left to do.
                    dispatch(editor, "compositionend");
                    dispatch(editor, "input");
                    if confirmed {
                        pair.assert_shows(composing);
                        assert_eq!(*pair.seen[0].borrow(), [composing], "{case}");
                    } else {
                        pair.assert_shows(held);
                        assert!(pair.seen[0].borrow().is_empty(), "{case}");
                        assert_eq!(editor.selection_start().unwrap(), Some(0), "{case}");
                        assert_eq!(editor.selection_end().unwrap(), Some(1), "{case}");
                        assert_eq!(
                            editor.selection_direction().unwrap().as_deref(),
                            Some("backward"),
                            "{case}"
                        );
                    }
                    pair.assert_untouched();
                    other.assert_untouched();
                    assert_eq!(other.inputs[0].value(), "");
                    pair.host.remove();
                    other.host.remove();
                }
            }
        }
    }
}

#[wasm_bindgen_test]
fn disabling_a_composing_field_loses_no_report() {
    for (rtl, start, composing) in TEXTS {
        for confirmed in [false, true] {
            let pair = Pair::new(rtl);
            pair.compose(start, composing);
            let typed = if confirmed { composing } else { start };
            type_text(&pair.inputs[0], typed);
            pair.write("host text", true);
            assert!(pair.inputs[0].disabled());
            // The browser ends it for the field that is now disabled.
            dispatch(&pair.inputs[0], "compositionend");
            dispatch(&pair.inputs[0], "input");
            if confirmed {
                pair.assert_shows(composing);
                assert_eq!(*pair.seen[0].borrow(), [composing]);
            } else {
                pair.assert_shows("host text");
                assert!(pair.seen[0].borrow().is_empty());
            }
            assert!(!pair.mount.tree().is_composing(pair.ids[0]));
            pair.assert_untouched();
            pair.host.remove();
        }
    }
}

#[wasm_bindgen_test]
fn the_mount_confirms_and_cancels_a_composition() {
    for (rtl, start, composing) in TEXTS {
        for how in [End::InputFirst, End::EndFirst, End::Blur] {
            for (confirm, held) in [(true, true), (false, true), (false, false)] {
                let pair = Pair::new(rtl);
                pair.compose(start, composing);
                if held {
                    pair.write("host text", false);
                }
                let (mount, id) = (&pair.mount, pair.ids[0]);
                let close = |confirm| {
                    if confirm {
                        mount.confirm_text_composition(id).unwrap()
                    } else {
                        mount.cancel_text_composition(id).unwrap()
                    }
                };
                assert!(close(confirm));
                assert!(!close(confirm));
                let (shown, reports) = match (confirm, held) {
                    (true, _) => (composing, vec![composing]),
                    (false, true) => ("host text", vec![]),
                    (false, false) => (start, vec![]),
                };
                pair.assert_shows(shown);
                end(&pair.inputs[0], shown, how);
                pair.assert_shows(shown);
                assert_eq!(*pair.seen[0].borrow(), reports);
                pair.assert_untouched();
                pair.host.remove();
            }
        }
    }
}

#[wasm_bindgen_test]
fn an_explicit_close_ends_the_browsers_composition() {
    for (rtl, start, composing) in TEXTS {
        for confirm in [true, false] {
            let pair = Pair::new(rtl);
            pair.compose(start, composing);
            let (editor, id) = (&pair.inputs[0], pair.ids[0]);
            // An input method goes on until the element loses focus, and
            // commits then.
            let live = Rc::new(Cell::new(true));
            let (session, target) = (live.clone(), editor.clone());
            let on_blur = Closure::<dyn FnMut()>::new(move || {
                if session.replace(false) {
                    type_text(&target, "browser");
                    dispatch(&target, "compositionend");
                }
            });
            editor
                .add_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
                .unwrap();
            let closed = if confirm {
                pair.mount.confirm_text_composition(id)
            } else {
                pair.mount.cancel_text_composition(id)
            };
            assert!(closed.unwrap());
            pair.assert_shows(if confirm { composing } else { start });
            assert!(pair.write("program", false));
            // The next update of the same session, if it still runs.
            if live.get() {
                type_text(editor, "late");
                dispatch(editor, "compositionend");
            }
            pair.assert_shows("program");
            let reports: &[&str] = if confirm { &[composing] } else { &[] };
            assert_eq!(*pair.seen[0].borrow(), reports);
            assert_eq!(pair.mount.tree().focused_text_field(), Some(id));
            assert_eq!(
                document().active_element().as_ref(),
                Some(editor.as_ref()),
                "the field keeps focus"
            );
            pair.assert_untouched();
            pair.host.remove();
        }
    }
}

#[wasm_bindgen_test]
fn a_disabled_field_takes_only_the_last_text_of_its_composition() {
    for (rtl, start, composing) in TEXTS {
        for name in ["compositionend", "blur"] {
            for held in [false, true] {
                let pair = Pair::new(rtl);
                pair.compose(start, composing);
                let editor = &pair.inputs[0];
                if held {
                    pair.write("host", false);
                }
                let last = format!("{composing}ほ");
                editor.set_attribute("disabled", "").unwrap();
                editor.set_value(if held { start } else { &last });
                dispatch(editor, name);
                let shown = if held { "host" } else { &last };
                pair.assert_shows(shown);
                let reports: &[&str] = if held { &[] } else { &[&last] };
                assert_eq!(*pair.seen[0].borrow(), reports, "{name}");

                // Without a composition a disabled input is not read.
                editor.set_value("ignored");
                for name in ["input", "compositionend", "blur"] {
                    dispatch(editor, name);
                }
                assert_eq!(value(&pair.mount, pair.ids[0]), shown);
                assert_eq!(*pair.seen[0].borrow(), reports, "{name}");
                pair.host.remove();
            }
        }
    }
}

#[wasm_bindgen_test]
fn disabling_through_the_mount_reports_the_text_not_yet_sent() {
    let pair = Pair::new(false);
    pair.compose("ab", "abに");
    pair.inputs[0].set_value("abにほ");
    pair.write("host", true);
    dispatch(&pair.inputs[0], "compositionend");
    pair.assert_shows("abにほ");
    assert_eq!(*pair.seen[0].borrow(), ["abにほ"]);
    pair.host.remove();
}

#[wasm_bindgen_test]
fn removing_a_composing_field_drops_its_composition() {
    let pair = Pair::new(false);
    pair.compose("ab", "abに");
    pair.write("host text", false);
    let editor = pair.inputs[0].clone();
    pair.mount.remove_child(pair.view, pair.ids[0]).unwrap();
    dispatch(&editor, "compositionend");
    dispatch(&editor, "input");
    assert!(pair.seen[0].borrow().is_empty());
    assert!(pair.mount.tree().get(pair.ids[0]).is_none());
    pair.assert_untouched();
    pair.host.remove();
}

#[wasm_bindgen_test]
fn a_field_made_read_only_while_composing_still_reports() {
    for (rtl, start, composing) in TEXTS {
        let seen = Seen::default();
        let field = mikui_core::components::TextField::new("").on_change({
            let seen = seen.clone();
            move |text| seen.borrow_mut().push(text)
        });
        let direction = if rtl { Direction::Rtl } else { Direction::Ltr };
        let view = mikui_core::components::View::new()
            .direction(direction)
            .child(field);
        let (tree, _) = mikui_core::components::Mikui::new()
            .child(view)
            .into_parts();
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
        let editor: HtmlInputElement = root
            .query_selector("input")
            .unwrap()
            .unwrap()
            .dyn_into()
            .unwrap();
        editor.focus().unwrap();
        type_text(&editor, start);
        seen.borrow_mut().clear();
        dispatch(&editor, "compositionstart");
        {
            let mut tree = owner.borrow_mut();
            let view = tree.get(tree.root()).unwrap().children[0];
            let id = tree.get(view).unwrap().children[0];
            tree.set_class(id, "readonly").unwrap();
        }
        editor.set_read_only(true);
        type_text(&editor, composing);
        end(&editor, composing, End::EndFirst);
        assert_eq!(*seen.borrow(), [composing]);
        assert_eq!(editor.value(), composing);
        root.remove();
    }
}

#[wasm_bindgen_test]
fn a_detached_editor_reports_on_confirm() {
    for (rtl, start, composing) in TEXTS {
        let pair = Pair::new(rtl);
        // Moved before it composes: taking a focused editor out blurs it.
        let fragment = document().create_document_fragment();
        fragment.append_child(&pair.inputs[0]).unwrap();
        type_text(&pair.inputs[0], start);
        pair.seen[0].borrow_mut().clear();
        dispatch(&pair.inputs[0], "compositionstart");
        type_text(&pair.inputs[0], composing);
        assert!(pair.mount.confirm_text_composition(pair.ids[0]).unwrap());
        pair.assert_shows(composing);
        assert_eq!(*pair.seen[0].borrow(), [composing]);
        pair.host.remove();
    }
}

#[wasm_bindgen_test]
fn a_blur_handler_that_takes_focus_keeps_it() {
    for (rtl, start, composing) in TEXTS {
        for confirm in [true, false] {
            let pair = Pair::new(rtl);
            pair.compose(start, composing);
            let other = pair.inputs[1].clone();
            let blurs = Rc::new(Cell::new(0));
            let count = blurs.clone();
            let on_other = Closure::<dyn FnMut()>::new(move || count.set(count.get() + 1));
            other
                .add_event_listener_with_callback("blur", on_other.as_ref().unchecked_ref())
                .unwrap();
            let target = other.clone();
            let on_blur = Closure::<dyn FnMut()>::new(move || target.focus().unwrap());
            pair.inputs[0]
                .add_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
                .unwrap();
            let id = pair.ids[0];
            assert!(if confirm {
                pair.mount.confirm_text_composition(id).unwrap()
            } else {
                pair.mount.cancel_text_composition(id).unwrap()
            });
            assert_eq!(document().active_element().as_ref(), Some(other.as_ref()));
            assert_eq!(blurs.get(), 0);
            assert_eq!(pair.mount.tree().focused_text_field(), Some(pair.ids[1]));
            pair.assert_shows(if confirm { composing } else { start });
            pair.host.remove();
        }
    }
}

#[wasm_bindgen_test]
fn a_close_does_not_scroll_to_the_editor() {
    for (rtl, start, composing) in TEXTS {
        let (host, app) = host_app();
        let seen = Seen::default();
        // A textarea beside it would keep the field from retained updates.
        let mount = app
            .child(View::new().child(field(&seen)))
            .child(View::new().child(Textarea::new("")))
            .mount()
            .unwrap();
        let style = "height: 40px; overflow: auto";
        let style = format!("{style}; direction: {}", if rtl { "rtl" } else { "ltr" });
        host.set_attribute("style", &style).unwrap();
        let spacer = document().create_element("div").unwrap();
        spacer.set_attribute("style", "height: 2000px").unwrap();
        host.append_child(&spacer).unwrap();
        let ids: Vec<_> = {
            let tree = mount.tree();
            let views = &tree.get(tree.root()).unwrap().children;
            views
                .iter()
                .map(|&view| tree.get(view).unwrap().children[0])
                .collect()
        };
        for (id, tag) in ids.into_iter().zip(["input", "textarea"]) {
            let editor = mount.root().query_selector(tag).unwrap().unwrap();
            let editor: HtmlElement = editor.dyn_into().unwrap();
            editor.focus().unwrap();
            editor
                .dispatch_event(&Event::new("compositionstart").unwrap())
                .unwrap();
            if let Some(input) = editor.dyn_ref::<HtmlInputElement>() {
                type_text(input, start);
                type_text(input, composing);
            }
            host.set_scroll_top(1000);
            let scrolled = host.scroll_top();
            assert!(scrolled > 500);
            assert!(mount.confirm_text_composition(id).unwrap(), "{tag}");
            assert_eq!(host.scroll_top(), scrolled, "{tag}");
            assert_eq!(
                document().active_element().as_ref(),
                Some(editor.as_ref()),
                "{tag}"
            );
        }
        drop(mount);
        host.remove();
    }
}

#[wasm_bindgen_test]
fn a_close_gives_focus_back_inside_a_shadow_root() {
    for (rtl, start, composing) in TEXTS {
        let pair = Pair::new(rtl);
        let outer = document().create_element("div").unwrap();
        document().body().unwrap().append_child(&outer).unwrap();
        let init = web_sys::ShadowRootInit::new(web_sys::ShadowRootMode::Closed);
        let shadow = outer.attach_shadow(&init).unwrap();
        shadow.append_child(&pair.host).unwrap();
        pair.compose(start, composing);
        let id = pair.ids[0];
        assert!(pair.mount.is_composing(id));
        assert!(pair.mount.confirm_text_composition(id).unwrap());
        assert!(!pair.mount.is_composing(id));
        assert_eq!(
            shadow.active_element().as_ref(),
            Some(pair.inputs[0].as_ref())
        );
        outer.remove();
    }
}

#[wasm_bindgen_test]
fn closing_a_text_field_again_from_blur_does_nothing() {
    for (confirm, again) in [(true, true), (true, false), (false, true), (false, false)] {
        let case = format!("confirm: {confirm}, again: {again}");
        let pair = Pair::new(false);
        pair.compose("ab", "abに");
        let Pair {
            host,
            mount,
            ids,
            inputs,
            seen,
            ..
        } = pair;
        let (mount, id) = (Rc::new(mount), ids[0]);
        let nested = Rc::new(RefCell::new(Vec::new()));
        let (inner, answers) = (Rc::clone(&mount), Rc::clone(&nested));
        let on_blur = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
            let composing = inner.is_composing(id);
            let closed = if again {
                inner.confirm_text_composition(id)
            } else {
                inner.cancel_text_composition(id)
            };
            // The tree is borrowed while it closes.
            let busy = matches!(closed, Err(DomUpdateError::Busy));
            answers.borrow_mut().push((busy, composing));
        });
        inputs[0]
            .add_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
            .unwrap();
        let closed = if confirm {
            mount.confirm_text_composition(id)
        } else {
            mount.cancel_text_composition(id)
        };
        inputs[0]
            .remove_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
            .unwrap();
        assert!(closed.unwrap(), "{case}");
        assert_eq!(*nested.borrow(), [(true, false)], "{case}");
        let shown = if confirm { "abに" } else { "ab" };
        assert_eq!(inputs[0].value(), shown, "{case}");
        assert_eq!(value(&mount, id), shown, "{case}");
        let reports: &[&str] = if confirm { &["abに"] } else { &[] };
        assert_eq!(*seen[0].borrow(), reports, "{case}");
        drop(mount);
        host.remove();
    }
}

#[wasm_bindgen_test]
fn a_read_only_textarea_takes_no_typing() {
    let (host, app) = host_app();
    let mount = app
        .child(Textarea::new("kept").class("readonly"))
        .mount()
        .unwrap();
    let editor: web_sys::HtmlTextAreaElement = mount
        .root()
        .query_selector("textarea")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    assert!(editor.read_only());
    drop(mount);
    host.remove();
}
