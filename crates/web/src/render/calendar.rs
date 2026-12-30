//! DOM projection of retained calendar controls. The app tree retains month,
//! selection, and focus while native buttons and selects keep stable nodes.
use std::{cell::RefCell, rc::Rc};

use mikui_core::components::{calendar, select};
use mikui_runtime::{AppTree, ButtonVariant, Node, NodeId, NodeKind};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Element, Event, HtmlButtonElement, HtmlElement, HtmlSelectElement, KeyboardEvent};

const NODE: &str = "data-calendar-node";

fn key(id: NodeId) -> String {
    format!("{}-{}", id.index(), id.generation())
}

fn node_id(element: &Element) -> Option<NodeId> {
    let encoded = element.get_attribute(NODE)?;
    let (index, generation) = encoded.split_once('-')?;
    Some(NodeId::from_raw(
        index.parse().ok()?,
        generation.parse().ok()?,
    ))
}

pub(super) fn project(
    tree: &AppTree,
    node: &Node,
    element: &Element,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<(), JsValue> {
    let Some(slot) = calendar::control_slot(node) else {
        return Ok(());
    };
    element.set_attribute(
        "data-slot",
        if calendar::is_root(node) {
            "calendar"
        } else {
            slot
        },
    )?;
    element.set_attribute(NODE, &key(node.id))?;
    if calendar::is_root(node) {
        let style = element.unchecked_ref::<HtmlElement>().style();
        if let Some((narrow, wide)) = calendar::cell_sides(tree, node.id) {
            style.set_property("--mikui-calendar-cell-narrow", &format!("{narrow}px"))?;
            if wide != narrow {
                style.set_property("--mikui-calendar-cell-wide", &format!("{wide}px"))?;
            }
        }
        if let Some(padding) = calendar::padding_width(tree, node.id) {
            style.set_property("--mikui-calendar-padding", &format!("{padding}px"))?;
        }
        element.set_attribute("role", "group")?;
        element.set_attribute("aria-label", "Calendar")?;
        element.remove_attribute("tabindex")?;
        listen(element, owner)?;
    } else if calendar::is_detached_preset(tree, node.id) {
        sync_control(node, element)?;
        listen_preset(element, owner)?;
    } else {
        sync_control(node, element)?;
    }
    Ok(())
}

fn sync_control(node: &Node, element: &Element) -> Result<(), JsValue> {
    if let Some(button) = element.dyn_ref::<HtmlButtonElement>() {
        let NodeKind::Button(props) = &node.kind else {
            return Ok(());
        };
        if calendar::has_token(node, calendar::DAY) {
            let variant = match props.variant {
                ButtonVariant::Primary => "btn-primary",
                ButtonVariant::Secondary => "btn-secondary",
                _ => "btn-ghost",
            };
            element.set_class_name(&format!("btn {variant} {}", node.class.raw()));
            // A day that changes its variant changes its colours too.
            if let Some(details) = &props.details {
                let size = details.size.map(mikui_runtime::ButtonSize::as_str);
                if let Some(metrics) =
                    mikui_style::button::sized(size, details.has_adornments(), false)
                {
                    super::apply_sized_button_style(
                        element,
                        props.variant,
                        size.unwrap_or("default"),
                        metrics,
                        details,
                    )?;
                }
            }
            button.set_disabled(props.disabled);
            button.set_tab_index(if !props.disabled && calendar::is_tab_stop(node) {
                0
            } else {
                -1
            });
            let name = props
                .details
                .as_ref()
                .and_then(|details| details.accessible_name.as_deref())
                .unwrap_or_default();
            // An empty cell is hidden by the stylesheet, and is not a day.
            let blank = calendar::has_token(node, "calendar-blank");
            element
                .class_list()
                .toggle_with_force("calendar-blank", blank)?;
            element.set_attribute("aria-label", name)?;
            element.set_attribute(
                "aria-pressed",
                &(props.variant != ButtonVariant::Ghost).to_string(),
            )?;
            if blank {
                element.set_attribute("aria-hidden", "true")?;
                element.remove_attribute("data-day")?;
            } else {
                element.remove_attribute("aria-hidden")?;
                element.set_attribute("data-day", name)?;
            }
            if calendar::has_token(node, "calendar-today") {
                element.set_attribute("aria-current", "date")?;
            } else {
                element.remove_attribute("aria-current")?;
            }
            if let Some((date, annotation)) = props.label.split_once('\n') {
                element.set_text_content(Some(date));
                let span = element.owner_document().unwrap().create_element("span")?;
                span.set_attribute("data-slot", "calendar-annotation")?;
                span.set_text_content(Some(annotation));
                element.append_child(&span)?;
            } else {
                element.set_text_content(Some(&props.label));
            }
        } else {
            button.set_disabled(props.disabled);
        }
        return Ok(());
    }
    match &node.kind {
        NodeKind::View(_) if calendar::has_token(node, "calendar-week") => {
            element.set_class_name(node.class.raw());
            element.toggle_attribute_with_force("hidden", node.resolved.hidden)?;
        }
        NodeKind::Text(text) => element.set_text_content(Some(&text.content)),
        NodeKind::Custom { props, .. } if calendar::is_picker(node) => {
            let input = element
                .query_selector("select")?
                .and_then(|input| input.dyn_into::<HtmlSelectElement>().ok());
            if let Some(input) = input {
                let index = select::selected_index(props).map_or(-1, |index| index as i32);
                input.set_selected_index(index);
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn update(root: &Element, tree: &AppTree) -> Result<(), JsValue> {
    let controls = root.query_selector_all(&format!("[{NODE}]"))?;
    for index in 0..controls.length() {
        if let Some(element) = controls
            .get(index)
            .and_then(|node| node.dyn_into::<Element>().ok())
        {
            if let Some(node) = node_id(&element).and_then(|id| tree.get(id)) {
                sync_control(node, &element)?;
            }
        }
    }
    Ok(())
}

fn listen(root: &Element, owner: &Rc<RefCell<AppTree>>) -> Result<(), JsValue> {
    use crate::render::windowed;
    for kind in ["click", "keydown", "change"] {
        let owner = owner.clone();
        let callback = Closure::wrap(Box::new(move |event: Event| {
            let Some(root) = event
                .current_target()
                .and_then(|target| target.dyn_into::<Element>().ok())
            else {
                return;
            };
            let Some(target) = event
                .target()
                .and_then(|target| target.dyn_into::<Element>().ok())
            else {
                return;
            };
            let Some(control) = target.closest(&format!("[{NODE}]")).ok().flatten() else {
                return;
            };
            let Some(id) = node_id(&control) else { return };
            let Some(root_id) = node_id(&root) else {
                return;
            };
            let focus = {
                let Ok(mut tree) = owner.try_borrow_mut() else {
                    return;
                };
                let focus = match kind {
                    "click" => match calendar::activate(&mut tree, id) {
                        Some(changed_root) if root_id == changed_root => None,
                        _ => return,
                    },
                    "change" => {
                        if !tree.get(id).is_some_and(calendar::is_picker) {
                            return;
                        }
                        // The native Select's target listener already saved
                        // the current index before this delegated callback.
                        None
                    }
                    _ => {
                        let Some(event) = event.dyn_ref::<KeyboardEvent>() else {
                            return;
                        };
                        if event.ctrl_key()
                            || event.alt_key()
                            || event.meta_key()
                            || event.shift_key()
                        {
                            return;
                        }
                        let Some((changed_root, focused)) =
                            calendar::navigate(&mut tree, id, &event.key())
                        else {
                            return;
                        };
                        if changed_root != root_id {
                            return;
                        }
                        event.prevent_default();
                        Some(focused)
                    }
                };
                let _ = update(&root, &tree);
                focus
            };
            if let Some(id) = focus {
                if let Ok(Some(element)) = root.query_selector(&format!("[{NODE}=\"{}\"]", key(id)))
                {
                    let _ = element.unchecked_ref::<HtmlElement>().focus();
                }
            }
        }) as Box<dyn FnMut(_)>);
        windowed::listen_for_element(root, root, kind, false, callback)?;
    }
    Ok(())
}

/// A preset outside its calendar: the calendar's own listener does not hear it.
fn listen_preset(button: &Element, owner: &Rc<RefCell<AppTree>>) -> Result<(), JsValue> {
    let owner = owner.clone();
    let callback = Closure::wrap(Box::new(move |event: Event| {
        let Some(button) = event
            .current_target()
            .and_then(|target| target.dyn_into::<Element>().ok())
        else {
            return;
        };
        let Ok(mut tree) = owner.try_borrow_mut() else {
            return;
        };
        let Some(root_id) = node_id(&button).and_then(|id| calendar::activate(&mut tree, id))
        else {
            return;
        };
        // The same app's calendar: another app on the page may reuse the key.
        let selector = format!("[{NODE}=\"{}\"]", key(root_id));
        let mut scope = button.parent_element();
        while let Some(ancestor) = scope {
            if let Ok(Some(root)) = ancestor.query_selector(&selector) {
                let _ = update(&root, &tree);
                return;
            }
            scope = ancestor.parent_element();
        }
    }) as Box<dyn FnMut(_)>);
    crate::render::windowed::listen_for_element(button, button, "click", false, callback)
}
