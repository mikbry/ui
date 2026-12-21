use mikui_runtime::{
    view_geometry::{ElementAttributes, TextContentHeight, ViewGeometry},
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
    if let Some(sizing) = tree.presentation::<TextContentHeight>(id) {
        let explicit = tree
            .get(id)
            .is_some_and(|node| mikui_layout::explicit_height_px(&node.resolved).is_some());
        if !explicit {
            let style = super::table_element_style(element)?;
            style.set_property("field-sizing", "content")?;
            style.set_property("min-height", &format!("{}px", sizing.minimum))?;
            style.set_property("box-sizing", "border-box")?;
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
        style.set_property("flex", "1 1 auto")?;
        style.set_property("overflow-y", "auto")?;
    }
    let Some(geometry) = tree.presentation::<ViewGeometry>(id) else {
        return Ok(());
    };
    let Some(node) = tree.get(id) else {
        return Ok(());
    };
    let style = super::table_element_style(element)?;
    if geometry.fill {
        style.set_property("flex", &format!("{} 1 0px", geometry.grow.unwrap_or(1)))?;
        style.set_property("min-width", "var(--mikui-flex-min, 0px)")?;
    }
    if !matches!(node.kind, mikui_runtime::NodeKind::View(_)) {
        if geometry.full_width {
            style.set_property("width", "100%")?;
        }
        return Ok(());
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
    if geometry.clip {
        style.set_property("overflow", "hidden")?;
    }
    Ok(())
}
