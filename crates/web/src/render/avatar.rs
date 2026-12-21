//! The sized Avatar uses phrasing elements so it can also appear inside a
//! native button. The tree keeps photos, labels and icons as ordinary leaves.
use mikui_runtime::{AppTree, Node, NodeKind};
use wasm_bindgen::JsValue;
use web_sys::{Document, Element};

use super::{class_has_token, icon, render_image};

pub(super) fn is_avatar(node: &Node) -> bool {
    class_has_token(node.class.raw(), "avatar-shaped")
}

pub(super) fn render(tree: &AppTree, node: &Node, document: &Document) -> Result<Element, JsValue> {
    let avatar = document.create_element("span")?;
    avatar.set_class_name(node.class.raw());
    let slot = if class_has_token(node.class.raw(), "avatar-group-count") {
        "avatar-group-count"
    } else {
        "avatar"
    };
    avatar.set_attribute("data-slot", slot)?;
    let size = if class_has_token(node.class.raw(), "avatar-size-sm") {
        "sm"
    } else if class_has_token(node.class.raw(), "avatar-size-lg") {
        "lg"
    } else {
        "default"
    };
    avatar.set_attribute("data-size", size)?;
    for child in node.children.iter().filter_map(|&id| tree.get(id)) {
        let element = match &child.kind {
            NodeKind::Image(image) => {
                let element = render_image(child, image, document)?;
                element.set_attribute("data-slot", "avatar-image")?;
                element
            }
            NodeKind::Text(text) => {
                let element = document.create_element("span")?;
                element.set_attribute("data-slot", "avatar-fallback")?;
                element.set_text_content(Some(&text.content));
                element
            }
            NodeKind::Icon(props) => icon::render_icon(child, props, document)?,
            NodeKind::View(_) if class_has_token(child.class.raw(), "avatar-badge") => {
                badge(tree, child, document)?
            }
            _ => continue,
        };
        avatar.append_child(&element)?;
    }
    Ok(avatar)
}

fn badge(tree: &AppTree, node: &Node, document: &Document) -> Result<Element, JsValue> {
    let badge = document.create_element("span")?;
    badge.set_class_name(node.class.raw());
    badge.set_attribute("data-slot", "avatar-badge")?;
    for child in node.children.iter().filter_map(|&id| tree.get(id)) {
        if let NodeKind::Icon(props) = &child.kind {
            let element = icon::render_icon(child, props, document)?;
            badge.append_child(&element)?;
        }
    }
    Ok(badge)
}
