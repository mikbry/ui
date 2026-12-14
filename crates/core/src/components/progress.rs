use mikui_runtime::{AccessRole, AppTree, ClassParseError, NodeId};
use serde_json::{json, Value};

use super::{Component, LowerToTree, LoweringRegistry};
use crate::headless::ProgressState;

/// Named, non-interactive task status. Starts indeterminate. Set a value
/// for determinate progress, e.g. `Progress::new("Upload").value(3.0).max(4.0)`.
pub struct Progress {
    name: String,
    value: Option<f32>,
    max: f32,
    disabled: bool,
    class: String,
}

impl Progress {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: None,
            max: 100.0,
            disabled: false,
            class: String::new(),
        }
    }

    /// Finite values are clamped to the final range. Pass None for unknown progress.
    pub fn value(mut self, value: impl Into<Option<f32>>) -> Self {
        self.value = value.into();
        self
    }

    /// Defaults to 100 for non-positive or non-finite maxima.
    pub fn max(mut self, max: f32) -> Self {
        self.max = max;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Component for Progress {}

impl LowerToTree for Progress {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let state = ProgressState::new(self.value, self.max);
        let props = json!({
            "value": state.value(),
            "max": state.max(),
            "a11y": {
                "role": AccessRole::ProgressBar,
                "name": if self.name.trim().is_empty() { "Progress" } else { &self.name },
                "description": state.status(),
                "disabled": self.disabled,
            }
        });
        tree.push_custom(parent, "progress", props, std::mem::take(&mut self.class))
    }
}

/// Read the same range on every backend, including trees built from raw props.
pub fn model(props: &Value) -> ProgressState {
    let number = |key: &str| props[key].as_f64().map(|n| n as f32);
    ProgressState::new(number("value"), number("max").unwrap_or(100.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::{access_semantics, NodeKind};

    #[test]
    fn named_status_has_no_focus_or_actions() {
        let app = Mikui::new()
            .child(
                Progress::new("Upload")
                    .value(5.0)
                    .max(4.0)
                    .disabled(true)
                    .class("w-48"),
            )
            .child(Progress::new("  ").value(f32::NAN).max(-1.0))
            .child(Progress::new("Copy").value(-0.0))
            .child(Progress::new("Sync").value(0.0));
        let tree = app.tree();
        let children = &tree.get(tree.root()).unwrap().children;
        for (index, (name, value, max, status)) in [
            ("Upload", Some(4.0), 4.0, "100%"),
            ("Progress", None, 100.0, "In progress"),
            ("Copy", Some(0.0), 100.0, "0%"),
            ("Sync", Some(0.0), 100.0, "0%"),
        ]
        .into_iter()
        .enumerate()
        {
            let node = tree.get(children[index]).unwrap();
            let NodeKind::Custom { type_name, props } = &node.kind else {
                panic!()
            };
            assert_eq!(type_name, "progress");
            assert_eq!(props["value"], json!(value));
            assert_eq!(props["max"], json!(max));
            assert_eq!(model(props), ProgressState::new(value, max));
            let semantics = access_semantics(node);
            assert_eq!(semantics.role, AccessRole::ProgressBar);
            assert_eq!(semantics.name.as_deref(), Some(name));
            assert_eq!(semantics.description.as_deref(), Some(status));
            assert_eq!(semantics.disabled, index == 0);
            assert!(!semantics.focusable);
            assert!(semantics.actions.is_empty());
        }
        assert_eq!(tree.get(children[0]).unwrap().class.raw(), "w-48");
    }

    #[test]
    fn raw_numbers_use_the_builder_policy() {
        assert_eq!(model(&json!({"value": -2, "max": 0})).value(), Some(0.0));
        assert_eq!(model(&json!({"value": 7, "max": 2})).fraction(), Some(1.0));
        assert_eq!(model(&json!({"value": "unknown"})).fraction(), None);
    }
}
