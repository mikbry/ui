use std::time::Duration;

use mikui_runtime::{AccessRole, AppTree, ClassParseError, Direction, NodeId};
use serde_json::{json, Value};

use super::{Component, LowerToTree, LoweringRegistry, View};
use crate::headless::{progress_name, ProgressState};

mod composed;
mod controlled;
pub use composed::{outputs, set_value};
pub use controlled::ControlledProgress;

/// Named, non-interactive task status. Starts indeterminate. Set a value
/// for determinate progress, e.g. `Progress::new("Upload").value(3.0).max(4.0)`.
pub struct Progress {
    name: String,
    value: Option<f32>,
    max: f32,
    disabled: bool,
    class: String,
    composed: Option<composed::Options>,
    origin: crate::origin::Origin,
}

impl Progress {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            name: name.into(),
            value: None,
            max: 100.0,
            disabled: false,
            class: String::new(),
            composed: None,
        }
    }

    /// Finite values are clamped to the final range. Pass None for unknown progress.
    pub fn value(mut self, value: impl Into<Option<f32>>) -> Self {
        self.value = value.into();
        self
    }

    /// Use the default 0–100 range if the supplied bounds are invalid.
    pub fn max(mut self, max: f32) -> Self {
        self.max = max;
        self
    }

    /// Use the shared progress landmark, track and indicator.
    pub fn composed(mut self) -> Self {
        self.options();
        self
    }

    fn options(&mut self) -> &mut composed::Options {
        self.composed.get_or_insert_with(Default::default)
    }

    pub fn min(mut self, min: f32) -> Self {
        self.options().min = min;
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.options().label = Some(label.into());
        self
    }

    pub fn show_value(mut self, show: bool) -> Self {
        self.options().show_value = show;
        self
    }

    pub fn direction(mut self, direction: Direction) -> Self {
        self.options().direction = Some(direction);
        self
    }

    pub fn arabic_digits(mut self, enabled: bool) -> Self {
        self.options().arabic_digits = enabled;
        self
    }

    /// Center the bar at the given percentage of the available width.
    pub fn width_percent(mut self, percent: u8) -> Self {
        self.options().width_percent = percent.min(100);
        self
    }

    /// Use the recipe's compact percentage width.
    pub fn compact(self) -> Self {
        self.width_percent(mikui_style::progress::progress().compact_percent)
    }

    pub fn max_width_sm(mut self) -> Self {
        self.options().max_width = Some(mikui_style::progress::progress().max_width);
        self
    }

    /// Schedule one progress update on platforms supporting retained view timers.
    pub fn value_after(mut self, delay: Duration, value: impl Into<Option<f32>>) -> Self {
        self.options().delayed = Some((delay, value.into()));
        self
    }

    pub(crate) fn controlled_range(mut self, value: f32, min: f32, max: f32) -> Self {
        self.value = Some(value);
        self.max = max;
        let options = self.options();
        options.min = min;
        options.delayed = None;
        self
    }

    /// Stack a bar above its control with the recipe's shared spacing and width.
    fn controlled_layout(mut progress: Progress, slider: impl Component + 'static) -> View {
        let mut layout = View::new().class(mikui_style::progress::progress().controls);
        if let Some(direction) = progress.options().direction.take() {
            layout = layout.direction(direction);
        }
        layout.child(progress).child(slider)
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
        let _origin = self.origin.enter();
        if let Some(options) = self.composed.as_ref() {
            return composed::lower(tree, parent, self, options);
        }
        let state = ProgressState::new(self.value, self.max);
        let props = json!({
            "value": state.value(),
            "max": state.max(),
            "a11y": {
                "role": AccessRole::ProgressBar,
                "name": progress_name(Some(&self.name)),
                "description": state.status(),
                "disabled": self.disabled,
            }
        });
        tree.push_custom(parent, "progress", props, std::mem::take(&mut self.class))
    }
}

/// Read the same range on every backend, including trees built from raw props.
pub fn model(props: &Value) -> ProgressState {
    ProgressState::from_props(props)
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
