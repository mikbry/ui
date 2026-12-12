//! Minimal test-only WebGPU fixture. Exports are driven with trusted WebDriver
//! keys by tests/menu_list_keyboard.mjs; no showcase or production mutation API.
use super::*;
use mikui_core::components::{AlertDialog, Button, MenuList, ScrollArea, View};
use serde_json::{json, Value};
use wasm_bindgen_test::wasm_bindgen_test;

thread_local! {
    static HANDLE: RefCell<Option<CanvasHandle>> = const { RefCell::new(None) };
    static CHANGES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static TARGET: RefCell<Option<(NodeId, NodeId, Value)>> = const { RefCell::new(None) };
}

fn menu(label: &str) -> MenuList {
    let mut menu = MenuList::new().item_disabled(label);
    for index in 1..10 {
        menu = if index == 2 {
            menu.item_disabled("Same")
        } else {
            menu.item("Same")
        };
    }
    menu.class("w-64 shrink-0").on_select(|index| {
        CHANGES.with_borrow_mut(|values| values.push(index.to_string()));
    })
}

#[wasm_bindgen]
pub async fn menu_keyboard_mount(
    canvas: web_sys::HtmlCanvasElement,
    windowed: bool,
) -> Result<(), JsValue> {
    CHANGES.with_borrow_mut(Vec::clear);
    let core = if windowed {
        mikui_core::components::Mikui::new().child(
            ScrollArea::windowed(80, std::num::NonZeroU32::new(72).unwrap(), |row| {
                MenuList::new()
                    .item(format!("Row {row}"))
                    .item("Same")
                    .on_select(move |index| {
                        CHANGES.with_borrow_mut(|values| values.push(format!("{row}:{index}")));
                    })
            })
            .class("h-24"),
        )
    } else {
        mikui_core::components::Mikui::new()
            .child(Button::new("Before").on_press(|| {}))
            .child(MenuList::new())
            .child(MenuList::new().item_disabled("All disabled"))
            .child(MenuList::new().item("Disabled").disabled(true))
            .child(MenuList::new().item("Hidden").class("hidden"))
            .child(MenuList::new().item("Handlerless").item("Same"))
            .child(
                ScrollArea::new().class("h-48 shrink-0").child(
                    View::new()
                        .class("flex flex-col shrink-0")
                        .child(View::new().class("h-64 shrink-0"))
                        .child(ScrollArea::new().class("h-32 shrink-0").child(menu("Main")))
                        .child(View::new().class("h-64 shrink-0")),
                ),
            )
            .child(Button::new("After").on_press(|| {}))
            .child(AlertDialog::new("Modal"))
    };
    let target = core.tree().nodes().find_map(|node| match &node.kind {
        NodeKind::Custom { type_name, props }
            if type_name == "menu_list" && props["items"][0] == "Main" =>
        {
            Some((node.id, node.parent.unwrap(), props.clone()))
        }
        _ => None,
    });
    TARGET.with_borrow_mut(|slot| *slot = target);
    let handle = mount(
        canvas,
        core,
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .map_err(|error| JsValue::from_str(&error.to_string()))?;
    HANDLE.with_borrow_mut(|slot| *slot = Some(handle));
    Ok(())
}

#[wasm_bindgen]
pub fn menu_keyboard_state() -> String {
    HANDLE.with_borrow(|slot| {
        let handle = slot.as_ref().unwrap();
        let app = handle.inner.borrow();
        let tree = app.core.tree();
        let id = app.focused_node;
        let (focus, selected, raw, row) = match id.and_then(|id| tree.get(id)) {
            Some(node) => match &node.kind {
                NodeKind::Custom { type_name, props } if type_name == "menu_list" => {
                    let index = mikui_core::components::menu_list::model(props).selected_index();
                    let rect = app.layouts.iter().find(|layout| layout.node == node.id)
                        .and_then(|layout| keyboard_focus_rect(tree, node.id, layout.rect, &app.theme));
                    (props["items"][0].as_str().unwrap_or("MenuList").to_string(), index,
                        props["selected_index"].clone(), rect)
                }
                _ => (handle_label(&node.kind), None, Value::Null, None),
            },
            _ => (String::new(), None, Value::Null, None),
        };
        let areas: Vec<Value> = id.into_iter().flat_map(|id| app.ancestor_scroll_areas(id)).map(|(id, outer)| {
            let viewport = app.scroll_viewports[&id].rect;
            json!({"offset": app.scroll_offsets.get(&id).copied().unwrap_or(0.0),
                "top": viewport.origin.y, "bottom": viewport.height_end(), "outer_top": outer.origin.y})
        }).collect();
        json!({"focus": focus, "selected": selected, "raw": raw,
            "row": row.map(|rect| json!({"top": rect.origin.y, "bottom": rect.height_end()})),
            "areas": areas, "armed": app.key_pressed_button.is_some(),
            "changes": CHANGES.with_borrow(Clone::clone),
            "modal": app.confirm_dialog.is_open(), "id": id.map(|id| format!("{id:?}")),
        }).to_string()
    })
}

fn handle_label(kind: &NodeKind) -> String {
    match kind {
        NodeKind::Button(props) => format!("Button: {}", props.label),
        NodeKind::ScrollArea(_) => "ScrollArea".into(),
        NodeKind::Custom { type_name, .. } => type_name.clone(),
        _ => String::new(),
    }
}

/// Live edits may be observed by projection or only by the release validator.
#[wasm_bindgen]
pub fn menu_keyboard_edit(operation: &str, project: bool) {
    HANDLE.with_borrow(|slot| {
        let handle = slot.as_ref().unwrap();
        if operation == "confirm" {
            handle.debug_open_confirm_dialog("Modal owns input");
            return;
        }
        let mut app = handle.inner.borrow_mut();
        TARGET.with_borrow(|target| {
            let (id, parent, original) = target.as_ref().unwrap();
            edit_menu(app.core.tree_mut(), *id, *parent, original, operation);
        });
        if project {
            app.rebuild_and_render();
        }
    });
}

fn edit_menu(tree: &mut AppTree, id: NodeId, parent: NodeId, original: &Value, operation: &str) {
    let mut props = match &tree.get(id).unwrap().kind {
        NodeKind::Custom { props, .. } => props.clone(),
        _ => original.clone(),
    };
    match operation {
        "restore" => {
            tree.get_mut(id).unwrap().kind = NodeKind::Custom {
                type_name: "menu_list".into(),
                props: original.clone(),
            };
            tree.set_class(id, "w-64 shrink-0").unwrap();
            if !tree.get(parent).unwrap().children.contains(&id) {
                tree.get_mut(parent).unwrap().children.push(id);
            }
        }
        "hide" => {
            tree.set_class(id, "hidden").unwrap();
        }
        "detach" => {
            tree.get_mut(parent)
                .unwrap()
                .children
                .retain(|child| *child != id);
        }
        "remove" => {
            tree.remove_node(id).unwrap();
            tree.push_custom(parent, "menu_list", original.clone(), "w-64 shrink-0")
                .unwrap();
        }
        "kind" => {
            tree.get_mut(id).unwrap().kind = NodeKind::Custom {
                type_name: "toggle".into(),
                props: json!({}),
            };
        }
        "alert" => {
            let trigger = tree
                .nodes()
                .find(|node| {
                    matches!(&node.kind,
                NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
                })
                .unwrap()
                .id;
            mikui_core::components::alert_dialog::open_alert_dialog(tree, trigger);
        }
        _ => {
            match operation {
                "selection" => props["selected_index"] = json!(3),
                "invalid" => props["selected_index"] = json!(999),
                "missing" => {
                    props.as_object_mut().unwrap().remove("selected_index");
                }
                "disabled_selection" => props["selected_index"] = json!(2),
                "last" => props["selected_index"] = json!(9),
                "items" => props["items"][1] = json!("Edited"),
                "disable_item" => props["item_disabled"][1] = json!(true),
                "disabled" => props["disabled"] = json!(true),
                "empty" => props["items"] = json!([]),
                "all_disabled" => props["item_disabled"] = json!(vec![true; 10]),
                "grow" => {
                    props["items"]
                        .as_array_mut()
                        .unwrap()
                        .extend((10..24).map(|_| json!("Added")));
                    props["selected_index"] = json!(23);
                }
                "live_handler" => {
                    let action = tree.actions_mut().register_local(|_| {
                        CHANGES.with_borrow_mut(|values| values.push("live".into()));
                    });
                    props["item_actions"][1] = serde_json::to_value(action).unwrap();
                }
                _ => panic!("unknown edit"),
            }
            tree.set_custom_props(id, &props);
        }
    }
    tree.mark_dirty();
}

#[wasm_bindgen_test]
fn menu_focus_uses_effective_enabled_selection_and_one_composite_stop() {
    let mut core = mikui_core::components::Mikui::new()
        .child(Button::new("Before").on_press(|| {}))
        .child(MenuList::new().item_disabled("Disabled").item("Enabled"))
        .child(MenuList::new())
        .child(MenuList::new().item_disabled("Disabled"))
        .child(MenuList::new().item("Disabled").disabled(true))
        .child(MenuList::new().item("Hidden").class("hidden"))
        .child(Button::new("After").on_press(|| {}));
    let children = &core.tree().get(core.tree().root()).unwrap().children;
    let layouts = super::tests::layouts_for(&core);
    assert_eq!(
        focus_order(core.tree(), &layouts),
        vec![children[0], children[1], children[6]]
    );
    assert_eq!(
        clicked_keyboard_focus(core.tree(), Some(children[1])),
        Some(children[1])
    );
    for &id in &children[2..5] {
        assert_eq!(clicked_keyboard_focus(core.tree(), Some(id)), None);
    }
    let theme = WgpuTheme::default();
    let rect = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 300.0));
    let row = keyboard_focus_rect(core.tree(), children[1], rect, &theme).unwrap();
    assert_eq!(
        row.origin.y,
        theme.panel_compact().padding.top + theme.body_style().line_height_px + 8.0
    );
    assert_eq!(row.size.height, theme.body_style().line_height_px + 8.0);
    for &id in &children[2..5] {
        assert_eq!(keyboard_focus_rect(core.tree(), id, rect, &theme), None);
    }
    let id = children[1];
    // Raw/older trees may omit flags or supply an invalid/disabled selection.
    for selection in [Value::Null, json!(999), json!(0)] {
        let props = json!({"items": ["Disabled", "Enabled"], "item_disabled": [true],
            "selected_index": selection});
        core.tree_mut().set_custom_props(id, &props);
        assert_eq!(
            keyboard_focus_rect(core.tree(), id, rect, &theme),
            Some(row)
        );
        assert!(is_keyboard_focusable_custom("menu_list", &props));
    }
    core.tree_mut()
        .set_custom_props(id, &json!({"items": ["Legacy"]}));
    assert!(is_keyboard_focusable_custom(
        "menu_list",
        &json!({"items": ["Legacy"]})
    ));
}
