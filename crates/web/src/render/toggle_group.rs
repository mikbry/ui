//! Native buttons own pointer, Enter and Space activation. Only navigation
//! and committing the resulting click need application handlers.
use super::{create_html_element, fire_action, windowed};
use mikui_core::{components::toggle_group, input::Key};
use mikui_runtime::{access_semantics, AccessRole, AppTree, Node, NodeId, NodeKind};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{prelude::*, JsCast};
use web_sys::{Document, Element, HtmlButtonElement, KeyboardEvent};

type Buttons = Vec<(NodeId, js_sys::WeakRef<HtmlButtonElement>)>;

fn sync(tree: &AppTree, buttons: &Buttons, group: Option<NodeId>) -> Result<(), JsValue> {
    let stop = group.and_then(|id| toggle_group::tab_stop(tree, id));
    for (id, weak) in buttons {
        let Some(button) = weak.deref() else { continue };
        let Some(node) = tree.get(*id) else {
            button.set_disabled(true);
            continue;
        };
        let (attr, pressed) = match access_semantics(node).role {
            AccessRole::Radio(value) => ("aria-checked", value),
            AccessRole::ToggleButton(value) => ("aria-pressed", value),
            _ => continue,
        };
        let disabled = !toggle_group::enabled(tree, *id);
        button.set_disabled(disabled);
        button.set_tab_index(if !disabled && (group.is_none() || stop == Some(*id)) {
            0
        } else {
            -1
        });
        button.set_attribute(attr, if pressed { "true" } else { "false" })?;
        button.set_attribute("data-state", if pressed { "on" } else { "off" })?;
    }
    Ok(())
}

pub(super) fn render(
    tree: &AppTree,
    node: &Node,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let group = matches!(&node.kind, NodeKind::Custom {type_name,..} if type_name=="toggle_group")
        .then_some(node.id);
    let mut root = None;
    if group.is_some() {
        let el = document.create_element("div")?;
        el.set_attribute("role", "group")?;
        el.set_attribute("data-slot", "toggle-group")?;
        el.set_attribute("data-spacing", "0")?;
        let semantics = access_semantics(node);
        if let Some(name) = semantics.name {
            el.set_attribute("aria-label", &name)?;
        }
        if semantics.disabled {
            el.set_attribute("aria-disabled", "true")?;
        }
        el.set_class_name(&format!("mikui-toggle-group {}", node.class.raw()));
        root = Some(el);
    }
    let ids = if group.is_some() {
        node.children.as_slice()
    } else {
        std::slice::from_ref(&node.id)
    };
    let mut buttons = Buttons::new();
    for &id in ids {
        let Some(item) = tree.get(id) else { continue };
        let NodeKind::Custom { props, type_name } = &item.kind else {
            continue;
        };
        if type_name != "toggle_button" {
            continue;
        }
        let button: HtmlButtonElement = create_html_element(document, "button")?;
        button.set_type("button");
        button.set_class_name(&format!("mikui-toggle {}", item.class.raw()));
        button.set_text_content(props["label"].as_str());
        let semantics = access_semantics(item);
        if let Some(name) = semantics.name {
            button.set_attribute("aria-label", &name)?;
        }
        if matches!(semantics.role, AccessRole::Radio(_)) {
            button.set_attribute("role", "radio")?;
        }
        if let Some(parent) = &root {
            button.set_attribute("data-slot", "toggle-group-item")?;
            button.set_attribute("data-spacing", "0")?;
            parent.append_child(&button)?;
            super::overlay::record(owner, id, button.as_ref());
        } else {
            button.set_attribute("data-slot", "toggle")?;
            root = Some(button.clone().into());
        }
        buttons.push((id, js_sys::WeakRef::new(&button)));
    }
    sync(tree, &buttons, group)?;
    let buttons = Rc::new(buttons);
    for &(id, ref weak) in buttons.iter() {
        let Some(button) = weak.deref() else { continue };
        let click = {
            let owner = Rc::clone(owner);
            let buttons = Rc::clone(&buttons);
            Closure::wrap(Box::new(move |_: web_sys::Event| {
                let action = toggle_group::activate(&mut owner.borrow_mut(), id);
                let _ = sync(&owner.borrow(), &buttons, group);
                if let Some((card, spacing)) = group.and_then(|group| {
                    mikui_core::components::card::spacing_choice(&owner.borrow(), group)
                }) {
                    if let Some(picker) = buttons
                        .first()
                        .and_then(|(_, weak)| weak.deref())
                        .and_then(|button| button.closest(".card-spacing-picker").ok().flatten())
                    {
                        let selector =
                            format!("[data-card-node='{}-{}']", card.index(), card.generation());
                        if let Ok(Some(card)) = picker.query_selector(&selector) {
                            if let Some(card) = card.dyn_ref::<web_sys::HtmlElement>() {
                                let _ = card.style().set_property(
                                    "--mikui-card-spacing",
                                    &format!("{}px", u16::from(spacing) * 4),
                                );
                            }
                        }
                    }
                }

                if let Some(Some(action)) = action {
                    fire_action(&owner, action.index(), action.generation());
                }
            }) as Box<dyn Fn(_)>)
        };
        button.set_onclick(Some(click.as_ref().unchecked_ref()));
        windowed::keep_listener(click);
        let owner = Rc::clone(owner);
        let buttons = Rc::clone(&buttons);
        let keydown = Closure::wrap(Box::new(move |event: KeyboardEvent| {
            if event.ctrl_key() || event.alt_key() || event.meta_key() {
                return;
            }
            let key = match event.key().as_str() {
                "Enter" | " " if event.repeat() => {
                    event.prevent_default();
                    return;
                }
                "ArrowRight" => Key::Right,
                "ArrowLeft" => Key::Left,
                "ArrowDown" => Key::Down,
                "ArrowUp" => Key::Up,
                "Home" => Key::Home,
                "End" => Key::End,
                _ => return,
            };
            let target = toggle_group::navigate(&mut owner.borrow_mut(), id, key);
            if let Some(target) = target {
                event.prevent_default();
                let _ = sync(&owner.borrow(), &buttons, group);
                if let Some(button) = buttons
                    .iter()
                    .find(|(id, _)| *id == target)
                    .and_then(|(_, weak)| weak.deref())
                {
                    let _ = button.focus();
                }
            }
        }) as Box<dyn Fn(_)>);
        button.set_onkeydown(Some(keydown.as_ref().unchecked_ref()));
        windowed::keep_listener(keydown);
    }
    root.ok_or_else(|| JsValue::from_str("Expected a toggle button or group"))
}
