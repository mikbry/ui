//! Bind disclosure slots after their containing subtree has been rendered.
use mikui_core::components::disclosure;
use mikui_runtime::{AppTree, Node, NodeId, NodeKind};
use std::cell::Cell;
use wasm_bindgen::JsValue;
use web_sys::{Document, Element};

const NODE: &str = "data-collapsible-node";

fn key(id: NodeId) -> String {
    format!("{}-{}", id.index(), id.generation())
}

fn has_token(node: &Node, token: &str) -> bool {
    node.class
        .raw()
        .split_whitespace()
        .any(|value| value == token)
}

pub(super) fn project(tree: &AppTree, node: &Node, element: &Element) -> Result<(), JsValue> {
    if matches!(&node.kind, NodeKind::Custom { type_name, props } if type_name == "disclosure_trigger" && props["composed"] == true)
    {
        element.set_attribute(NODE, &key(node.id))?;
    } else if has_token(node, "collapsible-panel") {
        thread_local! { static NEXT_PANEL: Cell<u32> = const { Cell::new(0) }; }
        let i = NEXT_PANEL.with(|next| {
            let i = next.get();
            next.set(i.wrapping_add(1));
            i
        });
        element.set_id(&format!("mikui-collapsible-panel-{i}"));
        element.set_attribute(NODE, &key(node.id))?;
        element.set_attribute("data-slot", "collapsible-content")?;
        super::set_content_display(element, !node.resolved.hidden);
    } else if has_token(node, "collapsible-composed") {
        element.set_attribute("data-slot", "collapsible")?;
        let triggers = element.query_selector_all("[data-slot=collapsible-trigger]")?;
        for i in 0..triggers.length() {
            use wasm_bindgen::JsCast;
            let Some(trigger) = triggers
                .item(i)
                .and_then(|item| item.dyn_into::<Element>().ok())
            else {
                continue;
            };
            if trigger.closest("[data-slot=collapsible]")?.as_ref() != Some(element) {
                continue;
            }
            let Some(id) = trigger.get_attribute(NODE) else {
                continue;
            };
            let Some((index, generation)) = id.split_once('-') else {
                continue;
            };
            let (Ok(index), Ok(generation)) = (index.parse(), generation.parse()) else {
                continue;
            };
            let trigger_id = NodeId::from_raw(index, generation);
            let Some(panel) = disclosure::content_id_of(tree, trigger_id) else {
                continue;
            };
            if let Some(panel) = element.query_selector(&format!("[{NODE}=\"{}\"]", key(panel)))? {
                trigger.set_attribute("aria-controls", &panel.id())?;
                state(
                    element,
                    &trigger,
                    disclosure::is_disclosure_open(tree, trigger_id),
                )?;
            }
        }
    }
    Ok(())
}

fn state(root: &Element, trigger: &Element, open: bool) -> Result<(), JsValue> {
    trigger.set_attribute("aria-expanded", if open { "true" } else { "false" })?;
    trigger.toggle_attribute_with_force("data-panel-open", open)?;
    root.toggle_attribute_with_force("data-open", open)?;
    Ok(())
}

pub(super) fn paint_button(
    document: &Document,
    element: &Element,
    node: &Node,
    props: &serde_json::Value,
) -> Result<(), JsValue> {
    let Some(button) = disclosure::button_presentation(props) else {
        return Ok(());
    };
    element.set_text_content(None);
    super::paint_button_content(document, element, node, &button)?;
    if let Some(indicator) = disclosure::leading_indicator(props) {
        let details = button.details.as_ref();
        let size = details.and_then(|details| details.size).unwrap_or_default();
        let link = details.is_some_and(|details| details.href.is_some());
        let size = mikui_style::button::button(size.as_str(), link).icon;
        let icon = super::icon::build_svg(document, size, indicator.document())?;
        icon.set_attribute("aria-hidden", "true")?;
        icon.set_attribute("data-icon", "inline-start")?;
        element.insert_before(&icon, element.first_child().as_ref())?;
    }
    let name = button
        .details
        .as_ref()
        .and_then(|details| details.accessible_name.as_deref())
        .unwrap_or(&button.label);
    element.set_attribute("aria-label", name)?;
    element.set_attribute("data-slot", "collapsible-trigger")?;
    Ok(())
}

pub(super) fn sync(tree: &AppTree, id: NodeId, trigger: &Element) -> Result<bool, JsValue> {
    let Some(node) = tree.get(id) else {
        return Ok(false);
    };
    let NodeKind::Custom { props, .. } = &node.kind else {
        return Ok(false);
    };
    if props["composed"] != true {
        return Ok(false);
    }
    if let Some(root) = trigger.closest("[data-slot=collapsible]")? {
        let open = disclosure::is_disclosure_open(tree, id);
        if let Some(document) = trigger.owner_document() {
            paint_button(&document, trigger, node, props)?;
            state(&root, trigger, open)?;
            if let Some(panel) = disclosure::content_id_of(tree, id) {
                if let Some(element) =
                    root.query_selector(&format!("[{NODE}=\"{}\"]", key(panel)))?
                {
                    super::set_content_display(&element, open);
                }
            }
        }
    }
    Ok(true)
}
