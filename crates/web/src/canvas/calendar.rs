//! Calendar geometry and state used by the browser parity checks.
use mikui_core::components::{calendar, select};
use mikui_runtime::NodeKind;
use serde_json::json;

use super::CanvasHandle;

impl CanvasHandle {
    /// Visible calendar controls and their scene bounds, for browser tests.
    pub fn debug_calendars(&self) -> String {
        let app = self.inner.borrow();
        let tree = app.core.tree();
        let boxes: std::collections::HashMap<_, _> = app
            .layouts
            .iter()
            .map(|layout| (layout.node, layout.rect))
            .collect();
        let values: Vec<_> = tree.nodes().filter_map(|node| {
            let slot = if calendar::is_root(node) { "calendar" } else { calendar::control_slot(node)? };
            let mut section = node;
            let sample = loop {
                if let Some(sample) = section.class.raw().split_whitespace().find_map(|token| token.strip_prefix("sample-id-")) {
                    break sample;
                }
                let Some(parent) = section.parent.and_then(|id| tree.get(id)) else { break "" };
                section = parent;
            };
            // A week number's cell holds its text.
            let text_child = node.children.first().and_then(|&id| tree.get(id));
            let name = match &node.kind {
                NodeKind::Text(text) => text.content.as_str(),
                NodeKind::View(_) if slot == "calendar-week-number" => match text_child.map(|c| &c.kind) {
                    Some(NodeKind::Text(text)) => text.content.as_str(),
                    _ => "",
                },
                NodeKind::Button(button) => button.label.as_str(),
                NodeKind::Custom { props, .. } if calendar::is_picker(node) => select::trigger_label(props),
                _ => "",
            };
            let state = match &node.kind {
                NodeKind::Button(button) => json!({
                    "disabled": button.disabled,
                    "selected": calendar::has_token(node, "calendar-selected") || calendar::has_token(node, "calendar-range-middle"),
                    "pressed": calendar::has_token(node, "calendar-selected"),
                }),
                NodeKind::Custom { props, .. } if calendar::is_picker(node) => json!({
                    "open": props["open"], "selectedIndex": select::selected_index(props),
                }),
                _ => json!({}),
            };
            let rect = boxes.get(&node.id).copied().or_else(|| {
                if !matches!(slot, "calendar" | "calendar-month") { return None; }
                let mut children = node.children.clone();
                let mut rect: Option<mikui_graphics::Rect> = None;
                while let Some(child) = children.pop() {
                    if let Some(bounds) = boxes.get(&child).copied() {
                        rect = Some(rect.map_or(bounds, |current| current.union(bounds)));
                    }
                    if let Some(child) = tree.get(child) {
                        children.extend(child.children.iter());
                    }
                }
                rect
            })?;
            Some(json!({
                "sample": sample, "slot": slot, "name": name, "state": state,
                "date": calendar::day_date(node).map(|date| date.to_string()),
                "focused": app.interaction.focused_node == Some(node.id),
                "x": rect.origin.x, "y": rect.origin.y,
                "width": rect.size.width, "height": rect.size.height,
            }))
        }).collect();
        json!(values).to_string()
    }
}
