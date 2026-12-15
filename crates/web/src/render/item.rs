//! Project the shared Item wrappers without the generic tabindex="-1".
//! Only grouped rows are list items. Controls use normal Button projection.
use mikui_runtime::{AppTree, Node, NodeKind};
use wasm_bindgen::JsValue;
use web_sys::Element;

pub(super) fn project(tree: &AppTree, node: &Node, el: &Element) -> Result<bool, JsValue> {
    let class = node.class.raw();
    if !class.starts_with("mikui-item") {
        return Ok(false);
    }
    let mut classes = class.split_ascii_whitespace();
    let slot = classes.next().unwrap().trim_start_matches("mikui-");
    match (slot, &node.kind) {
        ("item-group", NodeKind::View(_)) => el.set_attribute("role", "list")?,
        ("item", NodeKind::View(_)) => {
            if node
                .parent
                .and_then(|id| tree.get(id))
                .is_some_and(|parent| parent.class.raw().starts_with("mikui-item-group "))
            {
                el.set_attribute("role", "listitem")?;
            }
            let mut size = "default";
            let mut variant = "default";
            for token in classes {
                match token {
                    "mikui-item-sm" => size = "sm",
                    "mikui-item-outline" => variant = "outline",
                    "mikui-item-muted" => variant = "muted",
                    _ => {}
                }
            }
            el.set_attribute("data-variant", variant)?;
            el.set_attribute("data-size", size)?;
        }
        ("item-media", NodeKind::View(_)) => {
            let variant = match classes.next() {
                Some("mikui-item-icon") => "icon",
                Some("mikui-item-image") => "image",
                _ => "default",
            };
            el.set_attribute("data-variant", variant)?;
            if variant != "default" {
                el.set_attribute("aria-hidden", "true")?;
            }
        }
        ("item-title" | "item-description" | "item-header" | "item-footer", NodeKind::Text(_))
        | ("item-separator", NodeKind::Custom { .. })
        | ("item-content" | "item-actions", NodeKind::View(_)) => {}
        ("item-body", NodeKind::View(_)) | ("item-art", NodeKind::Text(_) | NodeKind::Image(_)) => {
            return Ok(true)
        }
        _ => return Ok(false),
    }
    el.set_attribute("data-slot", slot)?;
    Ok(true)
}
