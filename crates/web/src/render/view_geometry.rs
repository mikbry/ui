use mikui_runtime::{
    view_geometry::{ElementAttributes, ViewGeometry},
    AppTree, NodeId,
};
use wasm_bindgen::JsValue;
use web_sys::Element;

/// Apply geometry and semantics at the ordinary element boundary.
pub(super) fn project(tree: &AppTree, id: NodeId, element: &Element) -> Result<(), JsValue> {
    if let Some(attributes) = tree.presentation::<ElementAttributes>(id) {
        for (name, value) in &attributes.0 {
            element.set_attribute(name, value)?;
        }
    }
    let Some(geometry) = tree.presentation::<ViewGeometry>(id) else {
        return Ok(());
    };
    let Some(node) = tree.get(id) else {
        return Ok(());
    };
    let style = super::table_element_style(element)?;
    for (property, value) in [
        ("max-width", geometry.max_width),
        ("height", geometry.height),
        ("gap", geometry.gap),
        ("padding", geometry.padding),
    ] {
        if let Some(px) = value {
            style.set_property(property, &format!("{px}px"))?;
        }
    }
    style.set_property("box-sizing", "border-box")?;
    if node.resolved.hidden {
        super::set_hidden_display(element, true)?;
    } else {
        style.set_property("display", "flex")?;
    }
    style.set_property(
        "flex-direction",
        if node.resolved.flex_column {
            "column"
        } else {
            "row"
        },
    )?;
    if node.resolved.items_center {
        style.set_property("align-items", "center")?;
    }
    if geometry.full_width {
        style.set_property("width", "100%")?;
    }
    if geometry.equal_children {
        element.set_attribute("data-equal-children", "")?;
    }
    if geometry.fill {
        style.set_property("flex", "1 1 0")?;
        style.set_property("min-width", "0")?;
    }
    if geometry.clip {
        style.set_property("overflow", "hidden")?;
        style.set_property("user-select", "none")?;
        style.set_property(
            "touch-action",
            if node.resolved.flex_column {
                "pan-x"
            } else {
                "pan-y"
            },
        )?;
    }
    Ok(())
}
