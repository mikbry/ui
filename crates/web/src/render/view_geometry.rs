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
    if tree
        .presentation::<mikui_runtime::view_geometry::Frameless>(id)
        .is_some()
    {
        let style = super::table_element_style(element)?;
        style.set_property("border", "0")?;
        style.set_property("background", "transparent")?;
        style.set_property("min-height", "0")?;
        style.set_property("flex", "1 1 0")?;
    }
    let Some(geometry) = tree.presentation::<ViewGeometry>(id) else {
        return Ok(());
    };
    let Some(node) = tree.get(id) else {
        return Ok(());
    };
    let style = super::table_element_style(element)?;
    if matches!(node.kind, mikui_runtime::NodeKind::Button(_)) && geometry.full_width {
        return style.set_property("width", "100%");
    }
    for (property, value) in [
        ("max-width", geometry.max_width),
        ("height", geometry.height),
        ("gap", geometry.gap),
        ("padding", geometry.padding),
        ("padding-inline", geometry.padding_inline),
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
    }
    Ok(())
}
