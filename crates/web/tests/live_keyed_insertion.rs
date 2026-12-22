#![cfg(target_arch = "wasm32")]
//! Ordinary owned mounts: bounded insertion, rollback and listener lifetime.

use mikui_runtime::{NodeId, NodeKind};
use mikui_web::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

fn host_app() -> (Element, Mikui) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    (host, app)
}

fn children(mount: &DomMount, parent: NodeId) -> Vec<NodeId> {
    mount.tree().get(parent).unwrap().children.clone()
}

fn elements(parent: &Element) -> Vec<Element> {
    (0..parent.children().length())
        .map(|at| parent.children().item(at).unwrap())
        .collect()
}

fn click(element: &Element) {
    element.clone().dyn_into::<HtmlElement>().unwrap().click();
}

fn state(mount: &DomMount) -> (String, u64, Option<u64>, bool, Option<NodeId>, String) {
    let tree = mount.tree();
    (
        serde_json::to_string(&tree.nodes().collect::<Vec<_>>()).unwrap(),
        tree.epoch(),
        tree.subtree_revision(tree.root()),
        tree.is_dirty(),
        tree.focused_text_field(),
        mount.root().outer_html(),
    )
}

fn replace_method(target: &JsValue, name: &str, method: &JsValue) -> JsValue {
    let original = js_sys::Reflect::get(target, &name.into()).unwrap();
    js_sys::Reflect::set(target, &name.into(), method).unwrap();
    original
}

#[wasm_bindgen_test]
fn keyed_root_insertion_retains_unicode_focus_identity_and_survives_removal_and_reorder() {
    let (host, app) = host_app();
    let mount = app
        .child(TextField::new("A🦀BC"))
        .child(Text::new("keep"))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let originals = elements(mount.root());
    let text_node = originals[1].first_child().unwrap();
    let input: HtmlInputElement = originals[0].clone().dyn_into().unwrap();

    let epoch = mount.tree().epoch();
    let blur_count = Rc::new(Cell::new(0));
    let c = blur_count.clone();
    let blur = Closure::<dyn FnMut()>::new(move || c.set(c.get() + 1));
    input
        .add_event_listener_with_callback("blur", blur.as_ref().unchecked_ref())
        .unwrap();
    input.focus().unwrap();
    input
        .set_selection_range_with_direction(1, 4, "backward")
        .unwrap();
    input
        .dispatch_event(&web_sys::Event::new("input").unwrap())
        .unwrap();
    let revisions: Vec<_> = ids
        .iter()
        .map(|id| mount.tree().subtree_revision(*id))
        .collect();
    let mut keys = mount
        .keyed_children(root, &[("input", ids[0]), ("text", ids[1])])
        .unwrap();
    let calls = Rc::new(Cell::new(0));
    let c = calls.clone();
    let payload = Rc::new(());
    let weak = Rc::downgrade(&payload);
    let inserted = keys
        .insert(
            "new",
            Some(&"input"),
            View::new()
                .class("flex gap-2")
                .child(Text::new("new text"))
                .child(
                    View::new()
                        .child(Button::new("new button").on_press(move || {
                            let _keep = &payload;
                            c.set(c.get() + 1);
                        }))
                        .child(TextField::new("é🦀new").id("inserted-input").invalid(true)),
                ),
        )
        .unwrap();
    let inserted_nodes = children(&mount, inserted);
    let new_text = inserted_nodes[0];
    let outer = elements(mount.root());
    let saved = outer[0].query_selector("button").unwrap().unwrap();
    assert_eq!(&outer[1..], originals);
    assert_eq!(originals[1].first_child(), Some(text_node.clone()));
    assert_eq!(
        document().active_element().as_ref(),
        Some(input.unchecked_ref())
    );
    assert_eq!(input.value(), "A🦀BC");
    assert_eq!(input.selection_start().unwrap(), Some(1));
    assert_eq!(input.selection_end().unwrap(), Some(4));
    assert_eq!(
        input.selection_direction().unwrap().as_deref(),
        Some("backward")
    );
    assert_eq!(blur_count.get(), 0);
    assert_eq!(mount.tree().epoch(), epoch);
    for (id, revision) in ids.iter().zip(revisions) {
        assert_eq!(mount.tree().subtree_revision(*id), revision);
    }
    assert!(matches!(&mount.tree().get(ids[0]).unwrap().kind,
        NodeKind::TextField(p) if p.caret == 1 && p.anchor == Some(6)));
    mount.set_text(new_text, "updated").unwrap();
    mount.set_text_class(new_text, "font-bold").unwrap();
    click(&saved);
    assert_eq!(calls.get(), 1);
    let inserted_field: HtmlInputElement = outer[0]
        .query_selector("input")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    assert_eq!(
        inserted_field.get_attribute("aria-invalid").as_deref(),
        Some("true")
    );
    inserted_field.set_value("à🦀!");
    inserted_field
        .set_selection_range_with_direction(1, 3, "backward")
        .unwrap();
    inserted_field
        .dispatch_event(&web_sys::Event::new("input").unwrap())
        .unwrap();
    let descendants = children(&mount, inserted_nodes[1]);
    assert!(matches!(&mount.tree().get(descendants[1]).unwrap().kind,
        NodeKind::TextField(p) if p.value == "à🦀!" && p.caret == 2 && p.anchor == Some(6)));
    let middle = keys
        .insert("middle", Some(&"text"), Text::new("middle"))
        .unwrap();
    let last = keys
        .insert(
            "last",
            None,
            Button::new("disabled")
                .disabled(true)
                .on_press(|| panic!("disabled")),
        )
        .unwrap();
    assert_eq!(
        children(&mount, root),
        [inserted, ids[0], middle, ids[1], last]
    );
    click(&elements(mount.root())[4]);
    keys.reorder(&["last", "text", "new", "input", "middle"])
        .unwrap();
    assert_eq!(
        document().active_element().as_ref(),
        Some(input.unchecked_ref())
    );
    keys.remove(&"new").unwrap();
    assert!(weak.upgrade().is_none());
    click(&saved);
    assert_eq!(calls.get(), 1, "saved removed listeners must be inert");
    assert!(mount.tree().get(inserted).is_none());
    assert!(mount.tree().get(new_text).is_none());
    assert!(matches!(
        keys.insert("new", None, Text::new("rebind")),
        Err(DomUpdateError::InvalidKeys)
    ));
    assert!(
        matches!(keys.insert("bad-anchor", Some(&"new"), Text::new("bad")), Err(DomUpdateError::MissingNode(id)) if id == inserted)
    );
    let reused = keys.insert("fresh", None, Text::new("fresh")).unwrap();
    assert!(mount.tree().get(inserted).is_none());
    assert_ne!(reused, inserted);
    assert!(matches!(
        mount.set_text_class(new_text, ""),
        Err(DomUpdateError::MissingNode(_))
    ));
    assert!(keys
        .reorder(&["fresh", "last", "text", "input", "middle"])
        .unwrap());
    input
        .remove_event_listener_with_callback("blur", blur.as_ref().unchecked_ref())
        .unwrap();
    drop(keys);
    drop(mount);
    assert_eq!(host.child_nodes().length(), 0);
    host.remove();
}

#[wasm_bindgen_test]
fn view_insertion_keeps_unrelated_projection_and_document_selection() {
    let (host, app) = host_app();
    let mount = app
        .child(
            View::new()
                .child(Text::new("A🦀BC"))
                .child(Text::new("other")),
        )
        .child(Card::new().child(Text::new("unsupported outside selected View")))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let originals = elements(mount.root());
    let view = &originals[0];
    let original_text = view.first_child().unwrap().first_child().unwrap();
    let selection = document().get_selection().unwrap().unwrap();
    selection
        .set_base_and_extent(&original_text, 4, &original_text, 1)
        .unwrap();
    let first = children(&mount, ids[0])[0];
    mount
        .insert_child(ids[0], Some(first), Text::new("before"))
        .unwrap();
    assert_eq!(selection.anchor_node(), Some(original_text.clone()));
    assert_eq!(selection.anchor_offset(), 4);
    assert_eq!(selection.focus_node(), Some(original_text));
    assert_eq!(selection.focus_offset(), 1);
    assert_eq!(elements(mount.root()), originals);
    // Container-bound endpoints also keep their exact object and offset.
    selection.set_base_and_extent(view, 2, view, 1).unwrap();
    mount
        .insert_child(ids[0], Some(first), View::new())
        .unwrap();
    assert_eq!(selection.anchor_node().as_ref(), Some(view.as_ref()));
    assert_eq!(selection.anchor_offset(), 2);
    assert_eq!(selection.focus_offset(), 1);
    selection.remove_all_ranges().unwrap();
    assert!(matches!(
        mount.insert_child(root, None, Text::new("root unsupported")),
        Err(DomUpdateError::UnsupportedScope(_))
    ));
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn invalid_keys_ids_anchors_and_busy_guards_are_write_free() {
    let (host, app) = host_app();
    let mount = app
        .child(View::new().child(Text::new("nested")))
        .child(Text::new("sibling"))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let nested = children(&mount, ids[0])[0];
    let mut keys = mount
        .keyed_children(root, &[("view", ids[0]), ("text", ids[1])])
        .unwrap();
    let before = state(&mount);
    assert!(matches!(
        keys.insert("view", None, Text::new("duplicate")),
        Err(DomUpdateError::InvalidKeys)
    ));
    assert!(matches!(
        keys.insert("new", Some(&"unknown"), Text::new("unknown")),
        Err(DomUpdateError::InvalidKeys)
    ));
    assert!(matches!(
        mount.insert_child(root, Some(nested), Text::new("foreign")),
        Err(DomUpdateError::InvalidKeys)
    ));
    assert!(matches!(
        mount.insert_child(root, Some(root), Text::new("root")),
        Err(DomUpdateError::InvalidKeys)
    ));
    let stale = NodeId::from_raw(ids[1].index(), ids[1].generation() + 1);
    assert!(
        matches!(mount.insert_child(stale, None, Text::new("missing")), Err(DomUpdateError::MissingNode(id)) if id == stale)
    );
    assert!(
        matches!(mount.insert_child(root, Some(stale), Text::new("missing")), Err(DomUpdateError::MissingNode(id)) if id == stale)
    );
    assert!(matches!(
        mount.insert_child(ids[1], None, Text::new("leaf")),
        Err(DomUpdateError::UnsupportedScope(_))
    ));
    let guard = mount.tree();
    assert!(matches!(
        keys.insert("new", None, Text::new("busy")),
        Err(DomUpdateError::Busy)
    ));
    drop(guard);
    assert_eq!(state(&mount), before);
    keys.insert("new", None, Text::new("retry")).unwrap();
    let direct = mount
        .insert_child(root, None, Text::new("unbound direct insertion"))
        .unwrap();
    let before = state(&mount);
    assert!(matches!(
        keys.insert("after-direct", None, Text::new("incomplete keys")),
        Err(DomUpdateError::InvalidKeys)
    ));
    assert_eq!(state(&mount), before);
    mount.remove_child(root, direct).unwrap();
    keys.insert("after-direct", None, Text::new("coverage recovered"))
        .unwrap();
    drop(keys);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn closed_insertion_set_rejects_nested_unsupported_shapes_without_allocating_or_leaking() {
    use mikui_core::components::RadioCards;

    struct Unknown;
    impl mikui_core::components::Component for Unknown {}
    let (host, app) = host_app();
    let mount = app.child(Text::new("keep")).mount().unwrap();
    let root = mount.tree().root();
    let before = state(&mount);
    macro_rules! reject {
        ($child:expr) => {{
            assert!(matches!(
                mount.insert_child(root, None, $child),
                Err(DomUpdateError::UnsupportedInsertion)
            ));
            assert_eq!(state(&mount), before);
        }};
    }
    reject!(Card::new().child(Text::new("card")));
    reject!(Text::from_markup("<b>rich</b>"));
    reject!(AspectRatio::new().child(Text::new("ratio")));
    reject!(ScrollArea::new());
    reject!(View::new().child(Unknown));
    reject!(View::new().child(RadioCards::new("Plan").option("Free", "For one person")));
    let payload = Rc::new(());
    let weak = Rc::downgrade(&payload);
    reject!(View::new()
        .child(Button::new("partial").on_press(move || {
            let _keep = &payload;
        }))
        .child(Card::new()));
    assert!(weak.upgrade().is_none());
    let mut too_many = View::new();
    for _ in 0..256 {
        too_many = too_many.child(Text::new("bounded"));
    }
    reject!(too_many);
    let mut too_deep = View::new();
    for _ in 0..32 {
        too_deep = View::new().child(too_deep);
    }
    reject!(too_deep);
    // The limit is inclusive and an empty View is supported.
    let mut bounded = View::new();
    for _ in 0..255 {
        bounded = bounded.child(Text::new("bounded"));
    }
    let id = mount.insert_child(root, None, bounded).unwrap();
    assert_eq!(children(&mount, id).len(), 255);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn passive_item_title_remains_editable_when_an_action_prevents_its_link() {
    use mikui_core::components::{Item, ItemGroup};
    let (host, app) = host_app();
    let mount = app
        .child(ItemGroup::new().item(Item::new("Old").link("#x").action(Button::new("Edit"))))
        .mount()
        .unwrap();
    let title = mount
        .tree()
        .nodes()
        .find(|node| matches!(&node.kind, NodeKind::Text(t) if t.content=="Old"))
        .unwrap()
        .id;
    assert!(mount.set_text(title, "New").unwrap());
    assert_eq!(
        mount
            .root()
            .query_selector("[data-slot=item-title]")
            .unwrap()
            .unwrap()
            .text_content()
            .as_deref(),
        Some("New")
    );
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn structural_link_wrappers_follow_the_child_across_viewport_bands() {
    use mikui_core::components::{Item, ItemGroup};
    let (host, app) = host_app();
    let mount = app
        .child(
            ItemGroup::new()
                .columns(3)
                .item(Item::new("Always hidden").link("#a").class("hidden"))
                .item(
                    Item::new("Small only")
                        .link("#b")
                        .class("hidden sm:block md:hidden"),
                )
                .item(Item::new("Before small").link("#c").class("sm:hidden")),
        )
        .mount()
        .unwrap();
    let group = elements(mount.root()).remove(0);
    let columns = elements(&elements(&group)[0]);
    assert!(columns[0].has_attribute("hidden"));
    let width = web_sys::window()
        .unwrap()
        .inner_width()
        .unwrap()
        .as_f64()
        .unwrap();
    let band = usize::from(width >= 640.) + usize::from(width >= 768.);
    let root = mount.tree().root();
    let group_id = children(&mount, root)[0];
    let row_id = children(&mount, group_id)[0];
    let wrappers = children(&mount, row_id);
    for (column, expected) in [(1, [true, false, true]), (2, [false, true, true])] {
        let wrapper = &columns[column];
        let id = wrappers[column];
        assert_eq!(
            wrapper
                .unchecked_ref::<HtmlElement>()
                .style()
                .get_property_value("box-sizing")
                .unwrap(),
            "border-box"
        );
        assert!(
            matches!(mount.insert_child(id, None, Text::new("extra")), Err(DomUpdateError::UnsupportedScope(node)) if node == id)
        );
        assert_eq!(wrapper.child_element_count(), 1);
        assert_eq!(wrapper.has_attribute("hidden"), expected[band]);
        assert_eq!(
            wrapper
                .unchecked_ref::<HtmlElement>()
                .style()
                .get_property_value("display")
                .unwrap()
                == "none",
            expected[band]
        );
        let link = wrapper.query_selector("a").unwrap().unwrap();
        assert!(!link.has_attribute("hidden"));
        assert_eq!(
            link.unchecked_ref::<HtmlElement>()
                .style()
                .get_property_value("display")
                .unwrap(),
            "flex"
        );
    }
    columns[1].set_attribute("data-resize-probe", "").unwrap();
    let states = js_sys::eval(
        r#"(() => {
        const node = document.querySelector('[data-resize-probe]');
        const rules = document.createElement('style');
        rules.textContent = '[data-resize-probe] {display:flex;width:100%;padding-inline:12px} [data-resize-probe][data-host-hidden] {display:none}';
        document.head.appendChild(rules);
        const saved = Object.getOwnPropertyDescriptor(window, 'innerWidth');
        try {
            return [320, 640, 767, 768, 700, 768, 640].map(width => {
                node.toggleAttribute('data-host-hidden', width === 700);
                Object.defineProperty(window, 'innerWidth', { configurable: true, value: width });
                window.dispatchEvent(new Event('resize'));
                if (node.getBoundingClientRect().width > node.parentElement.clientWidth + 1) return 'overflow';
                return getComputedStyle(node).display;
            }).join(',');
        } finally {
            rules.remove();
            node.removeAttribute('data-host-hidden');
            if (saved) Object.defineProperty(window, 'innerWidth', saved);
            else delete window.innerWidth;
            window.dispatchEvent(new Event('resize'));
        }
    })()"#,
    )
    .unwrap();
    assert_eq!(
        states.as_string().as_deref(),
        Some("none,flex,flex,none,none,none,flex")
    );
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn inserted_shortcuts_retain_their_surface_and_reject_unbound_popups() {
    use mikui_core::components::{Kbd, KbdGroup, Tooltip};
    let (host, app) = host_app();
    let mount = app
        .child(Kbd::new("⏎").accessible_name("Return"))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    mount
        .insert_child(root, None, Kbd::new("⏎").accessible_name("Return"))
        .unwrap();
    let caps = elements(mount.root());
    assert_eq!(caps.len(), 2);
    for cap in caps {
        assert_eq!(cap.tag_name(), "KBD");
        assert_eq!(cap.get_attribute("role").as_deref(), Some("img"));
        assert_eq!(cap.get_attribute("aria-label").as_deref(), Some("Return"));
        assert_eq!(cap.get_attribute("data-slot").as_deref(), Some("kbd"));
        assert!(!cap.has_attribute("tabindex"));
        let style = cap.unchecked_ref::<HtmlElement>().style();
        assert!(!style.get_property_value("background").unwrap().is_empty());
        assert!(!style
            .get_property_value("border-radius")
            .unwrap()
            .is_empty());
    }
    let before = state(&mount);
    let hint = Tooltip::shortcut(
        Button::new("Save"),
        "Save changes",
        KbdGroup::new().key("S"),
    );
    assert!(matches!(
        mount.insert_child(root, None, hint),
        Err(DomUpdateError::UnsupportedInsertion)
    ));
    assert_eq!(state(&mount), before);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn inserted_item_group_keeps_passive_part_semantics_and_presentation() {
    use mikui_core::components::item::{Item, ItemGroup, ItemSize, ItemVariant, ItemWidth};
    use mikui_runtime::view_geometry::{ContentInsets, ViewGeometry};

    let group = || {
        ItemGroup::new().width(ItemWidth::Md).item(
            Item::new("Backup")
                .description("Saved locally.")
                .variant(ItemVariant::Outline)
                .size(ItemSize::Sm),
        )
    };
    let (host, app) = host_app();
    let mount = app.child(group()).mount().unwrap();
    let root = mount.tree().root();
    let original = children(&mount, root)[0];
    let inserted = mount.insert_child(root, None, group()).unwrap();

    {
        let tree = mount.tree();
        let original_item = tree.get(original).unwrap().children[0];
        let inserted_item = tree.get(inserted).unwrap().children[0];
        assert_eq!(
            tree.presentation::<ViewGeometry>(inserted),
            tree.presentation::<ViewGeometry>(original)
        );
        assert_eq!(
            tree.presentation::<ContentInsets>(inserted_item),
            tree.presentation::<ContentInsets>(original_item)
        );
    }
    for group in elements(mount.root()) {
        assert_eq!(group.get_attribute("role").as_deref(), Some("list"));
        assert_eq!(
            group.get_attribute("data-slot").as_deref(),
            Some("item-group")
        );
        let item = group.query_selector("[data-slot=item]").unwrap().unwrap();
        assert_eq!(item.get_attribute("role").as_deref(), Some("listitem"));
        assert_eq!(item.get_attribute("data-size").as_deref(), Some("sm"));
        assert_eq!(
            item.get_attribute("data-variant").as_deref(),
            Some("outline")
        );
        let content = item
            .query_selector("[data-slot=item-content]")
            .unwrap()
            .unwrap();
        let title = content
            .query_selector("[data-slot=item-title]")
            .unwrap()
            .unwrap();
        let description = content
            .query_selector("[data-slot=item-description]")
            .unwrap()
            .unwrap();
        assert_eq!(title.tag_name(), "DIV");
        assert_eq!(title.text_content().as_deref(), Some("Backup"));
        assert_eq!(
            description.text_content().as_deref(),
            Some("Saved locally.")
        );
        for part in [&group, &item, &content, &title, &description] {
            assert!(!part.has_attribute("tabindex"), "{}", part.outer_html());
        }
        let style = |element: &Element, property| {
            element
                .unchecked_ref::<HtmlElement>()
                .style()
                .get_property_value(property)
                .unwrap()
        };
        assert_eq!(style(&group, "max-width"), "448px");
        assert!(!style(&item, "border-radius").is_empty());
        assert_eq!(style(&description, "-webkit-line-clamp"), "2");
    }
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn stale_identity_payload_order_and_mount_surface_reject_then_recover() {
    let (host, app) = host_app();
    let mount = app
        .child(View::new().child(Text::new("nested")))
        .child(Text::new("tail"))
        .mount()
        .unwrap();
    let root = mount.tree().root();
    let ids = children(&mount, root);
    let originals = elements(mount.root());
    let assert_stale = || {
        let before = state(&mount);
        assert!(matches!(
            mount.insert_child(ids[0], None, Text::new("new")),
            Err(DomUpdateError::StaleBinding(_))
        ));
        assert_eq!(state(&mount), before);
    };
    let nested = originals[0].first_element_child().unwrap();
    let clone = nested.clone_node_with_deep(true).unwrap();
    originals[0].replace_child(&clone, &nested).unwrap();
    assert_stale();
    originals[0].replace_child(&nested, &clone).unwrap();
    nested.set_text_content(Some("host changed"));
    assert_stale();
    nested.set_text_content(Some("nested"));
    let injected = document().create_text_node("injected");
    originals[0].append_child(&injected).unwrap();
    assert_stale();
    originals[0].remove_child(&injected).unwrap();
    originals[1].append_child(&nested).unwrap();
    assert_stale();
    originals[0].append_child(&nested).unwrap();
    mount
        .root()
        .insert_before(&originals[1], Some(&originals[0]))
        .unwrap();
    assert_stale();
    mount.root().append_child(&originals[1]).unwrap();
    host.remove_child(mount.root()).unwrap();
    assert_stale();
    host.append_child(mount.root()).unwrap();
    let foreign_host = document().create_element("div").unwrap();
    document()
        .body()
        .unwrap()
        .append_child(&foreign_host)
        .unwrap();
    foreign_host.append_child(mount.root()).unwrap();
    assert_stale();
    host.append_child(mount.root()).unwrap();
    foreign_host.remove();
    mount
        .insert_child(ids[0], None, Text::new("recovered"))
        .unwrap();
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn native_attachment_failure_rolls_back_keys_generations_actions_and_saved_listeners() {
    let (host, app) = host_app();
    let mount = app.child(Text::new("keep")).mount().unwrap();
    let root = mount.tree().root();
    let original_id = children(&mount, root)[0];
    let mut keys = mount
        .keyed_children(root, &[("keep", original_id)])
        .unwrap();
    let before = state(&mount);
    let calls = Rc::new(Cell::new(0));
    let c = calls.clone();
    let payload = Rc::new(());
    let weak = Rc::downgrade(&payload);
    let saved = js_sys::Array::new();
    let throw = js_sys::Function::new_with_args(
        "saved",
        "return function(node) { saved.push(node); throw new Error('insertion control'); }",
    )
    .call1(&JsValue::NULL, &saved)
    .unwrap();
    let original = replace_method(mount.root(), "insertBefore", &throw);
    assert!(matches!(
        keys.insert(
            "new",
            None,
            View::new()
                .child(Button::new("failed").on_press(move || {
                    let _keep = &payload;
                    c.set(c.get() + 1);
                }))
                .child(TextField::new("failed field"))
        ),
        Err(DomUpdateError::Dom(_))
    ));
    replace_method(mount.root(), "insertBefore", &original);
    assert_eq!(state(&mount), before);
    assert!(weak.upgrade().is_none());
    let failed: Element = saved.get(0).dyn_into().unwrap();
    assert!(!failed.is_connected());
    click(&failed.query_selector("button").unwrap().unwrap());
    assert_eq!(calls.get(), 0);
    assert!(matches!(
        keys.reorder(&["keep", "new"]),
        Err(DomUpdateError::InvalidKeys)
    ));
    let c = calls.clone();
    let inserted = keys
        .insert(
            "new",
            None,
            View::new()
                .child(Button::new("retry same action slot").on_press(move || c.set(c.get() + 10)))
                .child(TextField::new("retry same field slot")),
        )
        .unwrap();
    // The aborted draft consumes neither a generation nor an action slot.
    assert_eq!(inserted, NodeId::from_raw(original_id.index() + 1, 0));
    click(&failed.query_selector("button").unwrap().unwrap());
    assert_eq!(calls.get(), 0);
    let failed_field: HtmlInputElement = failed
        .query_selector("input")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    failed_field.set_value("zombie");
    failed_field
        .dispatch_event(&web_sys::Event::new("input").unwrap())
        .unwrap();
    failed_field
        .dispatch_event(&web_sys::Event::new("blur").unwrap())
        .unwrap();
    let field_id = children(&mount, inserted)[1];
    assert!(matches!(&mount.tree().get(field_id).unwrap().kind,
        NodeKind::TextField(p) if p.value == "retry same field slot"));
    click(&mount.root().query_selector("button").unwrap().unwrap());
    assert_eq!(calls.get(), 10);
    let mover = replace_method(mount.root(), "moveBefore", &JsValue::UNDEFINED);
    keys.insert("append-without-mover", None, Text::new("append"))
        .unwrap();
    replace_method(mount.root(), "moveBefore", &mover);
    drop(keys);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn partial_dom_construction_failure_detaches_saved_nested_handlers() {
    let (host, app) = host_app();
    let mount = app.child(Text::new("keep")).mount().unwrap();
    let root = mount.tree().root();
    let before = state(&mount);
    let saved = js_sys::Array::new();
    let original = js_sys::Reflect::get(&document(), &"createElement".into()).unwrap();
    let failing = js_sys::Function::new_with_args(
        "original,saved",
        r#"
        return function(tag, ...args) {
            if (tag === 'p') throw new Error('partial construction');
            const element = original.call(this, tag, ...args);
            if (tag === 'button') saved.push(element);
            return element;
        };
    "#,
    )
    .call2(&JsValue::NULL, &original, &saved)
    .unwrap();
    let payload = Rc::new(());
    let weak = Rc::downgrade(&payload);
    replace_method(&document(), "createElement", &failing);
    let result = mount.insert_child(
        root,
        None,
        View::new()
            .child(Button::new("saved failed").on_press(move || {
                let _keep = &payload;
                panic!("failed listener");
            }))
            .child(View::new().child(TextField::new("failed")))
            .child(Text::new("fail here")),
    );
    replace_method(&document(), "createElement", &original);
    assert!(matches!(result, Err(DomUpdateError::Dom(_))));
    assert_eq!(state(&mount), before);
    assert!(weak.upgrade().is_none());
    assert_eq!(saved.length(), 1);
    click(&saved.get(0).dyn_into::<Element>().unwrap());
    mount
        .insert_child(root, None, Text::new("recovered"))
        .unwrap();
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn native_attachment_keeps_owner_busy_and_replays_new_and_surviving_unicode_field_events() {
    let (host, app) = host_app();
    let mount = Rc::new(app.child(TextField::new("old")).mount().unwrap());
    let root = mount.tree().root();
    let old_id = children(&mount, root)[0];
    let old: HtmlInputElement = mount
        .root()
        .first_element_child()
        .unwrap()
        .dyn_into()
        .unwrap();
    old.focus().unwrap();
    let (other_host, other_app) = host_app();
    let other = Rc::new(other_app.child(TextField::new("other")).mount().unwrap());
    let other_root = other.tree().root();
    assert_eq!(other_root, root);
    assert_eq!(children(&other, other_root)[0], old_id);
    let outer = mount.clone();
    let independent = other.clone();
    let old_input = old.clone();
    let hook = Closure::<dyn FnMut(Element)>::new(move |new_subtree: Element| {
        assert!(matches!(
            outer.insert_child(root, None, Text::new("reentrant")),
            Err(DomUpdateError::Busy)
        ));
        assert!(matches!(
            outer.remove_child(root, old_id),
            Err(DomUpdateError::Busy)
        ));
        assert!(matches!(
            outer.reorder_children(root, &[old_id]),
            Err(DomUpdateError::Busy)
        ));
        old_input.set_value("é🦀one");
        old_input
            .set_selection_range_with_direction(1, 3, "backward")
            .unwrap();
        old_input
            .dispatch_event(&web_sys::Event::new("input").unwrap())
            .unwrap();
        let nested = independent
            .insert_child(other_root, None, TextField::new("nested"))
            .unwrap();
        let nested_input: HtmlInputElement = independent
            .root()
            .last_element_child()
            .unwrap()
            .dyn_into()
            .unwrap();
        nested_input.focus().unwrap();
        assert_eq!(independent.tree().focused_text_field(), Some(nested));
        let new_input: HtmlInputElement = new_subtree
            .query_selector("input")
            .unwrap()
            .unwrap()
            .dyn_into()
            .unwrap();
        new_input.focus().unwrap();
        new_input.set_value("A🦀BC");
        new_input
            .set_selection_range_with_direction(1, 4, "backward")
            .unwrap();
        new_input
            .dispatch_event(&web_sys::Event::new("input").unwrap())
            .unwrap();
    });
    let original = js_sys::Reflect::get(mount.root(), &"insertBefore".into()).unwrap();
    let insertion = js_sys::Function::new_with_args(
        "original,hook",
        r#"
        return function(node, anchor) {
            const result = original.call(this, node, anchor);
            hook(node);
            return result;
        };
    "#,
    )
    .call2(&JsValue::NULL, &original, hook.as_ref())
    .unwrap();
    replace_method(mount.root(), "insertBefore", &insertion);
    let inserted = mount
        .insert_child(root, None, View::new().child(TextField::new("new")))
        .unwrap();
    replace_method(mount.root(), "insertBefore", &original);
    let new_id = children(&mount, inserted)[0];
    assert_eq!(mount.tree().focused_text_field(), Some(new_id));
    assert!(matches!(&mount.tree().get(old_id).unwrap().kind,
        NodeKind::TextField(p) if p.value == "é🦀one" && p.caret == 2 && p.anchor == Some(6)));
    assert!(matches!(&mount.tree().get(new_id).unwrap().kind,
        NodeKind::TextField(p) if p.value == "A🦀BC" && p.caret == 1 && p.anchor == Some(6)));
    let active: HtmlInputElement = document().active_element().unwrap().dyn_into().unwrap();
    assert_eq!(active.value(), "A🦀BC");
    assert_eq!(
        active.selection_direction().unwrap().as_deref(),
        Some("backward")
    );
    drop(hook);
    mount.remove_child(root, inserted).unwrap();
    drop(mount);
    drop(other);
    host.remove();
    other_host.remove();
}

#[wasm_bindgen_test]
fn failed_attachment_discards_field_queue_and_new_ids_are_safe_to_reuse() {
    let (host, app) = host_app();
    let mount = app.child(TextField::new("unchanged")).mount().unwrap();
    let root = mount.tree().root();
    let old = mount.root().first_element_child().unwrap();
    let before = state(&mount);
    let original = js_sys::Reflect::get(mount.root(), &"insertBefore".into()).unwrap();
    let insertion = js_sys::Function::new_with_args(
        "old",
        r#"
        return function(node) {
            old.value = 'host edit during failure';
            old.dispatchEvent(new Event('input'));
            const input = node.querySelector('input');
            input.value = 'aborted new value';
            input.dispatchEvent(new Event('input'));
            throw new Error('discard operation events');
        };
    "#,
    )
    .call1(&JsValue::NULL, &old)
    .unwrap();
    replace_method(mount.root(), "insertBefore", &insertion);
    assert!(matches!(
        mount.insert_child(root, None, View::new().child(TextField::new("failed"))),
        Err(DomUpdateError::Dom(_))
    ));
    replace_method(mount.root(), "insertBefore", &original);
    // The host's own native value edit persists; the aborted runtime events do not.
    assert_eq!(state(&mount), before);
    let inserted = mount
        .insert_child(root, None, View::new().child(TextField::new("retry")))
        .unwrap();
    let new_id = children(&mount, inserted)[0];
    assert!(
        matches!(&mount.tree().get(new_id).unwrap().kind, NodeKind::TextField(p) if p.value == "retry")
    );
    old.dispatch_event(&web_sys::Event::new("input").unwrap())
        .unwrap();
    let old_id = children(&mount, root)[0];
    assert!(
        matches!(&mount.tree().get(old_id).unwrap().kind, NodeKind::TextField(p) if p.value == "host edit during failure")
    );
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn inserted_callback_removes_itself_inserts_and_reorders_then_releases_payload() {
    let slot = Rc::new(RefCell::new(None::<DomMount>));
    let (host, app) = host_app();
    let mount = app.child(Text::new("status")).mount().unwrap();
    let root = mount.tree().root();
    let status = children(&mount, root)[0];
    let order = Rc::new(RefCell::new(Vec::new()));
    let outer_slot = slot.clone();
    let outer_order = order.clone();
    let payload = Rc::new(());
    let weak = Rc::downgrade(&payload);
    mount
        .insert_child(
            root,
            Some(status),
            Button::new("inserted callback").on_press(move || {
                let _keep = &payload;
                outer_order.borrow_mut().push("start");
                let slot = outer_slot.borrow();
                let mount = slot.as_ref().unwrap();
                let self_id = children(mount, root)[0];
                let active = mount.root().first_element_child().unwrap();
                mount.remove_child(root, self_id).unwrap();
                click(&active);
                let nested_order = outer_order.clone();
                let new_id = mount
                    .insert_child(
                        root,
                        None,
                        Button::new("next").on_press(move || nested_order.borrow_mut().push("new")),
                    )
                    .unwrap();
                click(&mount.root().last_element_child().unwrap());
                mount.set_text(status, "inserted then removed").unwrap();
                mount.reorder_children(root, &[new_id, status]).unwrap();
                let (nested_host, nested_app) = host_app();
                let nested = nested_app.mount().unwrap();
                let nested_root = nested.tree().root();
                nested
                    .insert_child(nested_root, None, Text::new("independent"))
                    .unwrap();
                drop(nested);
                nested_host.remove();
                outer_order.borrow_mut().push("end");
            }),
        )
        .unwrap();
    let saved = mount.root().first_element_child().unwrap();
    *slot.borrow_mut() = Some(mount);
    click(&saved);
    assert_eq!(*order.borrow(), ["start", "new", "end"]);
    assert!(weak.upgrade().is_none());
    click(&saved);
    assert_eq!(*order.borrow(), ["start", "new", "end"]);
    let mount = slot.borrow_mut().take().unwrap();
    let surviving_button = mount.root().first_element_child().unwrap();
    drop(mount);
    click(&surviving_button);
    assert_eq!(*order.borrow(), ["start", "new", "end"]);
    host.remove();
}

#[wasm_bindgen_test]
fn rejected_payload_destructor_can_edit_the_committed_owner_and_create_another_mount() {
    struct Reenter {
        mount: Rc<DomMount>,
        status: NodeId,
        drops: Rc<Cell<usize>>,
    }
    impl Drop for Reenter {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            self.mount.set_text(self.status, "destructor").unwrap();
            let root = self.mount.tree().root();
            self.mount
                .insert_child(root, None, Text::new("reentered"))
                .unwrap();
            let (host, app) = host_app();
            let nested = app.mount().unwrap();
            let root = nested.tree().root();
            nested
                .insert_child(root, None, Text::new("nested"))
                .unwrap();
            drop(nested);
            host.remove();
        }
    }
    let (host, app) = host_app();
    let mount = Rc::new(app.child(Text::new("status")).mount().unwrap());
    let root = mount.tree().root();
    let status = children(&mount, root)[0];
    let drops = Rc::new(Cell::new(0));
    let reenter = Reenter {
        mount: mount.clone(),
        status,
        drops: drops.clone(),
    };
    let original = replace_method(
        mount.root(),
        "insertBefore",
        &js_sys::Function::new_no_args("throw new Error('fail')"),
    );
    // Restore the native method in the destructor before its nested insertion.
    let restore_root = mount.root().clone();
    struct Restore {
        root: Element,
        method: JsValue,
        _payload: Reenter,
    }
    impl Drop for Restore {
        fn drop(&mut self) {
            replace_method(&self.root, "insertBefore", &self.method);
        }
    }
    let payload = Restore {
        root: restore_root,
        method: original,
        _payload: reenter,
    };
    assert!(matches!(
        mount.insert_child(
            root,
            None,
            Button::new("rejected").on_press(move || {
                let _keep = &payload;
            })
        ),
        Err(DomUpdateError::Dom(_))
    ));
    assert_eq!(drops.get(), 1);
    assert_eq!(children(&mount, root).len(), 2);
    assert_eq!(
        mount
            .root()
            .first_element_child()
            .unwrap()
            .text_content()
            .as_deref(),
        Some("destructor")
    );
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn nested_app_outside_selected_view_keeps_its_equal_ids_handlers_and_cleanup_owner() {
    let (host, app) = host_app();
    let outer = app
        .child(View::new().child(Text::new("ordinary")))
        .child(Card::new().child(Text::new("nested host")))
        .mount()
        .unwrap();
    let outer_root = outer.tree().root();
    let parent = children(&outer, outer_root)[0];
    let card = outer.root().last_element_child().unwrap();
    let nested_host = document().create_element("div").unwrap();
    nested_host.set_id("app");
    card.append_child(&nested_host).unwrap();
    let nested_app = Mikui::new().unwrap();
    nested_host.remove_attribute("id").unwrap();
    let nested = nested_app.mount().unwrap();
    let nested_root = nested.tree().root();
    assert_eq!(outer_root, nested_root);
    let calls = Rc::new(Cell::new(0));
    let c = calls.clone();
    let payload = Rc::new(());
    let weak = Rc::downgrade(&payload);
    let nested_id = nested
        .insert_child(
            nested_root,
            None,
            Button::new("nested action").on_press(move || {
                let _keep = &payload;
                c.set(c.get() + 1);
            }),
        )
        .unwrap();
    assert_eq!(
        parent, nested_id,
        "independent owners deliberately reuse raw IDs"
    );
    let nested_button = nested.root().first_element_child().unwrap();
    let outer_new = outer
        .insert_child(parent, None, Text::new("new outer"))
        .unwrap();
    click(&nested_button);
    assert_eq!(calls.get(), 1);
    outer.remove_child(parent, outer_new).unwrap();
    click(&nested_button);
    assert_eq!(calls.get(), 2);
    assert_eq!(card.last_element_child(), Some(nested_host.clone()));
    drop(nested);
    assert!(weak.upgrade().is_none());
    click(&nested_button);
    assert_eq!(calls.get(), 2);
    outer
        .insert_child(parent, None, Text::new("still live"))
        .unwrap();
    drop(outer);
    host.remove();
}

#[wasm_bindgen_test]
fn multi_error_fields_keep_bindings_through_insert_rollback_reorder_and_removal() {
    use mikui_core::components::Field;
    let field = || Field::new("Name", TextField::new("")).errors(["Required", "Too short"]);
    let (host, app) = host_app();
    let mount = app.child(field()).mount().unwrap();
    let root = mount.tree().root();
    let original = children(&mount, root)[0];
    let prior = state(&mount);
    let fail = js_sys::Function::new_with_args(
        "child, before",
        "Node.prototype.insertBefore.call(this, child, before); throw Error('after attachment')",
    );
    let method = replace_method(mount.root(), "insertBefore", &fail);
    assert!(matches!(
        mount.insert_child(root, None, field()),
        Err(DomUpdateError::Dom(_))
    ));
    replace_method(mount.root(), "insertBefore", &method);
    assert_eq!(state(&mount), prior);

    let inserted = mount.insert_child(root, Some(original), field()).unwrap();
    let pair = elements(mount.root());
    let mut ids = Vec::new();
    for wrapper in &pair {
        let alert = wrapper.query_selector("[role=alert]").unwrap().unwrap();
        let list = alert.query_selector("ul").unwrap().unwrap();
        assert_eq!(list.children().length(), 2);
        let label = wrapper.query_selector("label").unwrap().unwrap();
        let input = wrapper.query_selector("input").unwrap().unwrap();
        assert_eq!(label.get_attribute("for").unwrap(), input.id());
        assert_eq!(input.get_attribute("aria-describedby").unwrap(), alert.id());
        ids.push(input.id());
    }
    assert_ne!(ids[0], ids[1]);
    let list_id = {
        let tree = mount.tree();
        let id = tree
            .nodes()
            .find(|n| tree.field_slot(n.id) == Some(mikui_runtime::FieldSlot::ErrorList))
            .unwrap()
            .id;
        id
    };
    let messages = children(&mount, list_id);
    assert!(mount
        .reorder_children(list_id, &[messages[1], messages[0]])
        .unwrap());
    mount.remove_child(list_id, messages[1]).unwrap();
    let extra = mount
        .insert_child(list_id, None, Text::new("Updated"))
        .unwrap();
    assert_eq!(children(&mount, list_id), [messages[0], extra]);
    let model_ids = mount
        .tree()
        .nodes()
        .filter_map(|n| match &n.kind {
            NodeKind::TextField(input) => input.id.clone(),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(model_ids.len(), 2);
    assert_ne!(model_ids[0], model_ids[1]);
    assert!(mount.reorder_children(root, &[original, inserted]).unwrap());
    assert_eq!(elements(mount.root()), [pair[1].clone(), pair[0].clone()]);
    mount.remove_child(root, original).unwrap();
    assert_eq!(elements(mount.root()), [pair[0].clone()]);
    mount.remove_child(root, inserted).unwrap();
    assert!(children(&mount, root).is_empty());
    host.remove();
}
