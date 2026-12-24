pub(crate) mod rail;
mod range;
pub use range::RangeSlider;

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};
use crate::headless::{HeadlessComponent, Slider as HeadlessSlider};

/// `value` is a start value, which the component then owns.
const FACTS: Facts = Facts {
    own_props: &["value"],
    ..Facts::NONE
};

/// Cross-platform `Slider` component (#580) — a stepped, keyboard/pointer-
/// operable numeric range.
///
/// Like [`super::Toggle`]/[`super::SegmentedSelect`], this lowers through
/// the [`NodeKind::Custom`] extension slot (`type_name = "slider"`) — see
/// [`super::MenuList`]'s doc for why. `mikui-graphics`'s
/// `components::slider`/`crate::headless::Slider` predate this issue but,
/// before #580, had no `AppTree` wiring on *any* backend. This builder is
/// `mikui-core`'s declarative front door onto that same headless logic.
///
/// It has no `on_change` yet: a slider's value is continuous, so one action
/// per outcome does not fit, and the slider does not fire its value with an
/// action. The current value lives in the tree itself (`"slider"`'s `value`
/// prop) — any code holding a `NodeId` and the tree can read it back.
///
/// Every backend's interaction path (console arrow keys, wgpu
/// click-to-position + drag, web's native `<input type="range">`) drives
/// the live value through [`set_value`]/[`set_fraction`]/[`increment`]/
/// etc. below — the single place a transient [`crate::headless::Slider`]
/// actually runs.
pub struct Slider {
    min: f32,
    max: f32,
    step: f32,
    value: f32,
    disabled: bool,
    class: String,
    origin: crate::origin::Origin,
}

impl Slider {
    pub(crate) fn model(&self) -> HeadlessSlider {
        HeadlessSlider::builder()
            .min(self.min)
            .max(self.max)
            .step(self.step)
            .value(self.value)
            .disabled(self.disabled)
            .build()
    }

    pub(crate) fn rail_root(&self) -> super::View {
        super::View::new().class(format!("{} {}", mikui_style::slider::ROOT, self.class))
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            min: 0.0,
            max: 1.0,
            step: 0.1,
            value: 0.0,
            disabled: false,
            class: String::new(),
        }
    }

    pub fn min(mut self, min: f32) -> Self {
        self.min = min;
        self
    }

    pub fn max(mut self, max: f32) -> Self {
        self.max = max;
        self
    }

    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    pub fn value(mut self, value: f32) -> Self {
        self.value = value;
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

impl Default for Slider {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Slider {}

impl LowerToTree for Slider {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let class = std::mem::take(&mut self.class);

        // Route the construction-time value through the headless
        // builder's own degenerate-input guards (`max <= min` widens,
        // `step <= 0.0` falls back) so the stored `value` prop is always
        // already snapped — exactly what `set_value`/`set_fraction` would
        // read back on the very first click, never a value the headless
        // type itself would never produce.
        let headless = self.model();
        let state = headless.state();

        let props = json!({
            "min": state.min,
            "max": state.max,
            "step": state.step,
            "value": state.value,
            "disabled": state.disabled,
        });
        let id = tree.push_custom(parent, "slider", props, class)?;
        tree.set_facts(id, &FACTS);
        // The view may have moved the range or the step.
        tree.set_before_compare(id, |_, _, kind| {
            if let NodeKind::Custom { props, .. } = kind {
                props["value"] = json!(model(props).state().value);
            }
        });
        Ok(id)
    }
}

/// Rehydrate the same range for retained paint and input, including raw
/// custom nodes that did not pass through the declarative builder.
pub fn model(props: &serde_json::Value) -> HeadlessSlider {
    let min = props.get("min").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let max = props.get("max").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
    let step = props.get("step").and_then(|v| v.as_f64()).unwrap_or(0.1) as f32;
    let value = props.get("value").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    HeadlessSlider::builder()
        .min(min)
        .max(max)
        .step(step)
        .value(value)
        .disabled(disabled)
        .build()
}

/// Reads `id`'s live `min`/`max`/`step`/`value`/`disabled` props, runs
/// `mutate` against a transient [`crate::headless::Slider`] seeded with
/// that state, and writes the result back via
/// [`AppTree::set_custom_props`] unconditionally — mirroring
/// [`super::toggle::activate`]'s "always write back, the caller always
/// marks dirty regardless of anything this function returns" contract
/// (there's no `ActionId` to return at all here — see [`Slider`]'s own
/// doc for why), so a mutation that lands on an already-clamped endpoint
/// still redraws rather than going stale. A no-op (including the
/// `disabled` node / non-`"slider"` node cases) leaves the tree
/// untouched.
fn set_value_with(tree: &mut AppTree, id: NodeId, mutate: impl FnOnce(&mut HeadlessSlider)) {
    let Some(node) = tree.get(id) else {
        return;
    };
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return;
    };
    if type_name != "slider" {
        return;
    }

    if !props.is_object() {
        return;
    }
    let mut headless = model(props);
    if headless.is_disabled() {
        return;
    }
    mutate(&mut headless);
    let new_value = headless.value();

    // Clone the whole props bag and overwrite only `value` — not rebuilt
    // from a fixed key list — mirroring `toggle::activate`'s own fix so a
    // node carrying backend-specific overrides doesn't lose them.
    let mut new_props = props.clone();
    new_props["value"] = json!(new_value);
    tree.set_custom_props(id, &new_props);
}

/// Set the value directly, clamped + snapped exactly like
/// [`crate::headless::Slider::set_value`] always is.
pub fn set_value(tree: &mut AppTree, id: NodeId, value: f32) {
    set_value_with(tree, id, |headless| headless.set_value(value));
}

/// Set the value from a `[0.0, 1.0]` fraction of `min..=max` — the
/// click-to-position / pointer-drag entry point, since a drag naturally
/// produces a fraction of the track width.
pub fn set_fraction(tree: &mut AppTree, id: NodeId, fraction: f32) {
    set_value_with(tree, id, |headless| headless.set_fraction(fraction));
}

/// `ArrowRight`/`ArrowUp` entry point.
pub fn increment(tree: &mut AppTree, id: NodeId) {
    set_value_with(tree, id, |headless| headless.increment());
}

/// `ArrowLeft`/`ArrowDown` entry point.
pub fn decrement(tree: &mut AppTree, id: NodeId) {
    set_value_with(tree, id, |headless| headless.decrement());
}

/// `PageUp` entry point.
pub fn page_increment(tree: &mut AppTree, id: NodeId) {
    set_value_with(tree, id, |headless| headless.page_increment());
}

/// `PageDown` entry point.
pub fn page_decrement(tree: &mut AppTree, id: NodeId) {
    set_value_with(tree, id, |headless| headless.page_decrement());
}

/// `Home` entry point.
pub fn jump_to_min(tree: &mut AppTree, id: NodeId) {
    set_value_with(tree, id, |headless| headless.jump_to_min());
}

/// `End` entry point.
pub fn jump_to_max(tree: &mut AppTree, id: NodeId) {
    set_value_with(tree, id, |headless| headless.jump_to_max());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;

    fn props_of(tree: &AppTree, id: NodeId) -> serde_json::Value {
        let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        props.clone()
    }

    #[test]
    fn slider_lowers_to_a_custom_node_with_its_construction_time_state() {
        let app = Mikui::new().child(
            Slider::new()
                .min(0.0)
                .max(10.0)
                .step(1.0)
                .value(4.0)
                .disabled(false),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(type_name, "slider");
        assert_eq!(props["min"], serde_json::json!(0.0));
        assert_eq!(props["max"], serde_json::json!(10.0));
        assert_eq!(props["step"], serde_json::json!(1.0));
        assert_eq!(props["value"], serde_json::json!(4.0));
        assert_eq!(props["disabled"], serde_json::json!(false));
    }

    #[test]
    fn construction_time_value_is_snapped_through_the_headless_guards() {
        let app = Mikui::new().child(Slider::new().min(0.0).max(10.0).step(3.0).value(5.0));
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        // Nearest multiple of 3 from 0: 6, not the raw 5.
        assert_eq!(props["value"], serde_json::json!(6.0));
    }

    #[test]
    fn set_value_clamps_and_writes_back_to_the_tree() {
        let mut app = Mikui::new().child(Slider::new().min(0.0).max(1.0).step(0.25).value(0.0));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        set_value(app.tree_mut(), id, 0.6);
        // Nearest multiple of 0.25 to 0.6 is 0.5.
        let value = props_of(app.tree(), id)["value"].as_f64().unwrap() as f32;
        assert!((value - 0.5).abs() < 1e-6);

        set_value(app.tree_mut(), id, 5.0);
        let value = props_of(app.tree(), id)["value"].as_f64().unwrap() as f32;
        assert_eq!(value, 1.0, "must clamp at max");
    }

    #[test]
    fn increment_and_decrement_step_and_clamp() {
        let mut app = Mikui::new().child(Slider::new().min(0.0).max(1.0).step(0.5).value(0.0));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        increment(app.tree_mut(), id);
        assert_eq!(props_of(app.tree(), id)["value"], serde_json::json!(0.5));
        increment(app.tree_mut(), id);
        increment(app.tree_mut(), id);
        assert_eq!(
            props_of(app.tree(), id)["value"],
            serde_json::json!(1.0),
            "must clamp at max"
        );
        decrement(app.tree_mut(), id);
        assert_eq!(props_of(app.tree(), id)["value"], serde_json::json!(0.5));
    }

    #[test]
    fn jump_to_min_and_max_and_page_steps() {
        let mut app = Mikui::new().child(Slider::new().min(0.0).max(10.0).step(1.0).value(0.0));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        page_increment(app.tree_mut(), id);
        assert_eq!(props_of(app.tree(), id)["value"], serde_json::json!(10.0));
        jump_to_min(app.tree_mut(), id);
        assert_eq!(props_of(app.tree(), id)["value"], serde_json::json!(0.0));
        jump_to_max(app.tree_mut(), id);
        assert_eq!(props_of(app.tree(), id)["value"], serde_json::json!(10.0));
        page_decrement(app.tree_mut(), id);
        assert_eq!(props_of(app.tree(), id)["value"], serde_json::json!(0.0));
    }

    #[test]
    fn set_fraction_round_trips_against_the_range() {
        let mut app = Mikui::new().child(Slider::new().min(0.0).max(10.0).step(0.1).value(0.0));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        set_fraction(app.tree_mut(), id, 0.5);
        let value = props_of(app.tree(), id)["value"].as_f64().unwrap() as f32;
        assert!((value - 5.0).abs() < 0.2);
    }

    #[test]
    fn set_value_preserves_props_it_does_not_own() {
        let mut app = Mikui::new();
        let root = app.tree().root();
        let id = app
            .tree_mut()
            .push_custom(
                root,
                "slider",
                json!({"min": 0.0, "max": 1.0, "step": 0.1, "value": 0.0, "x": 5.0}),
                "",
            )
            .unwrap();

        set_value(app.tree_mut(), id, 0.5);

        let props = props_of(app.tree(), id);
        assert_eq!(props["x"], serde_json::json!(5.0));
    }

    #[test]
    fn mutation_on_a_disabled_slider_is_a_no_op() {
        let mut app = Mikui::new().child(Slider::new().min(0.0).max(1.0).value(0.5).disabled(true));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        increment(app.tree_mut(), id);
        assert_eq!(props_of(app.tree(), id)["value"], serde_json::json!(0.5));
    }

    #[test]
    fn mutation_on_a_non_slider_node_is_a_no_op() {
        let mut app = Mikui::new().child(super::super::Badge::new("x"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        // Must not panic even though the node carries no slider props.
        increment(app.tree_mut(), id);
    }
}
