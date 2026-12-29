pub(crate) mod parts;
pub(crate) mod rail;
mod range;
pub use mikui_style::measured::shadcn_nova::slider::Orientation;
pub use range::RangeSlider;

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

use super::{view_input::ViewEvent, Component, LowerToTree, LoweringRegistry};
use crate::headless::{HeadlessComponent, Slider as HeadlessSlider, SliderValues};

/// Of a hand-pushed `"slider"` custom node, `value` is the slider's own.
const FACTS: Facts = Facts {
    own_props: &["value"],
    ..Facts::NONE
};

/// A stepped, keyboard and pointer operable slider with any number of thumbs,
/// horizontal or vertical.
///
/// It lowers to elements: a root (`slider-root`) holds a control
/// (`slider-control`), which holds the track (`slider-track`) with its filled
/// range (`slider-range`) and, after the track, one `slider-thumb` for each
/// value. Every thumb is a focus stop. The control is as thick as the track;
/// the thumbs reach over its edges.
///
/// A drag pushes the other thumbs; keys stop at them. It has no `on_change`:
/// the values live in the tree and [`read`] returns them.
///
/// Values a user has set are kept when a view runs again. A new range or step
/// snaps them; new start values are taken only if their number changes.
pub struct Slider {
    min: f32,
    max: f32,
    step: f32,
    large_step: Option<f32>,
    values: Vec<f32>,
    orientation: Orientation,
    label: String,
    thumb_labels: Vec<String>,
    disabled: bool,
    class: String,
    origin: crate::origin::Origin,
}

impl Slider {
    pub(crate) fn model(&self) -> SliderValues {
        self.config().model()
    }

    fn config(&self) -> parts::Config {
        parts::Config {
            min: self.min,
            max: self.max,
            step: self.step,
            large_step: self.large_step,
            values: self.values.clone(),
            orientation: self.orientation,
            label: self.label.clone(),
            thumb_labels: self.thumb_labels.clone(),
            disabled: self.disabled,
            id: None,
            invalid: false,
            range: false,
            group: true,
            output: None,
        }
    }

    fn root_class(&self) -> String {
        let layout = match self.orientation {
            Orientation::Horizontal => "slider-root w-full",
            Orientation::Vertical => "slider-root h-full",
        };
        format!("{layout} {}", self.class).trim_end().to_owned()
    }

    /// The empty root, for a composition that mounts the parts itself.
    pub(crate) fn root_view(&self) -> super::View {
        super::View::new().class(self.root_class())
    }

    /// Mount the parts below `root`, whose input `owner` holds.
    pub(crate) fn mount_parts(
        &self,
        tree: &mut AppTree,
        root: NodeId,
        owner: NodeId,
    ) -> Result<parts::Parts, ClassParseError> {
        parts::mount(tree, root, owner, None, self.config())
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            min: 0.0,
            max: 1.0,
            step: 0.1,
            large_step: None,
            values: vec![0.0],
            orientation: Orientation::Horizontal,
            label: String::new(),
            thumb_labels: Vec::new(),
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

    /// The start value of a single thumb.
    pub fn value(mut self, value: f32) -> Self {
        self.values = vec![value];
        self
    }

    /// One start value for each thumb.
    pub fn values(mut self, values: impl IntoIterator<Item = f32>) -> Self {
        self.values = values.into_iter().collect();
        self
    }

    pub fn orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// The accessible name of the slider, and of each thumb without its own.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// The accessible names of the thumbs, from the lowest.
    pub fn thumb_labels(mut self, labels: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.thumb_labels = labels.into_iter().map(Into::into).collect();
        self
    }

    /// The amount that shift with an arrow, PageUp and PageDown move. The
    /// default is ten steps.
    pub fn large_step(mut self, amount: f32) -> Self {
        self.large_step = Some(amount);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Classes of the root. A vertical slider takes a height here, such as
    /// `h-40`; it is never shorter than the reference's least height.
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
        let root = tree.push_view(parent, self.root_class())?;
        let mounted = self.mount_parts(tree, root, root)?;
        if let Some(&thumb) = mounted.thumbs.first() {
            tree.set_binding(root, super::field::FieldTarget(thumb));
            tree.declare_ids::<super::field::FieldTarget>(root);
        }
        parts::bind_input(tree, root, input);
        parts::keep_across_runs(tree, root);
        Ok(root)
    }
}

fn input(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    parts::handle(tree, root, event)
}

/// Which element of a `Slider`, `RangeSlider` or `ControlledProgress` a node
/// is, for a host that draws them. The thumbs are children of the control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderPart {
    Root,
    Control,
    Track,
    Range,
    Thumb,
}

pub fn part(tree: &AppTree, id: NodeId) -> Option<SliderPart> {
    if tree.binding::<parts::Parts>(id).is_some() {
        return Some(SliderPart::Root);
    }
    let parent = tree.get(id)?.parent?;
    if let Some(found) = tree.binding::<parts::Parts>(parent) {
        return (found.control == id).then_some(SliderPart::Control);
    }
    let above = tree.get(parent)?.parent?;
    if let Some(found) = tree.binding::<parts::Parts>(above) {
        if found.track == id {
            return Some(SliderPart::Track);
        }
        return found.thumbs.contains(&id).then_some(SliderPart::Thumb);
    }
    // The range is the track's child.
    let found = tree.binding::<parts::Parts>(tree.get(above)?.parent?)?;
    (found.range == id).then_some(SliderPart::Range)
}

/// The root of the slider that `id` is, owns or is a thumb of.
pub fn root_of(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    parts::root_of(tree, id)
}

/// The root of the slider whose control `id` is.
pub fn root_of_control(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    (part(tree, id) == Some(SliderPart::Control))
        .then(|| tree.get(id)?.parent)
        .flatten()
}

/// One thumb as a host tells assistive technology about it.
#[derive(Clone, Debug, PartialEq)]
pub struct ThumbReading {
    pub name: Option<String>,
    pub value: f32,
    /// The limits: in a `RangeSlider` the neighbouring thumbs.
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub text: Option<String>,
    pub vertical: bool,
    pub disabled: bool,
}

/// Read one thumb of a mounted slider.
pub fn thumb(tree: &AppTree, id: NodeId) -> Option<ThumbReading> {
    if part(tree, id) != Some(SliderPart::Thumb) {
        return None;
    }
    let root = parts::root_of(tree, id)?;
    let (config, model) = parts::current(tree, root)?;
    let attributes = &tree
        .presentation::<mikui_runtime::view_geometry::ElementAttributes>(id)?
        .0;
    let attribute = |name| {
        attributes
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.as_str())
    };
    let number = |name| attribute(name)?.parse::<f32>().ok();
    Some(ThumbReading {
        name: attribute("aria-label").map(str::to_owned),
        value: number("aria-valuenow")?,
        min: number("aria-valuemin")?,
        max: number("aria-valuemax")?,
        step: model.step(),
        text: attribute("aria-valuetext").map(str::to_owned),
        vertical: config.orientation == Orientation::Vertical,
        disabled: parts::disabled(tree, root, config),
    })
}

/// What a slider in a tree holds now.
#[derive(Clone, Debug, PartialEq)]
pub struct SliderReading {
    /// In ascending order, one for each thumb.
    pub values: Vec<f32>,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub large_step: f32,
    pub disabled: bool,
    pub orientation: Orientation,
    /// The thumbs' elements. Empty for a `"slider"` custom node, which is one
    /// control.
    pub thumbs: Vec<NodeId>,
}

/// Read a slider: a `Slider`'s or `RangeSlider`'s root, one of its thumbs, or
/// a `"slider"` custom node.
pub fn read(tree: &AppTree, id: NodeId) -> Option<SliderReading> {
    if let Some(root) = parts::root_of(tree, id) {
        let (config, model) = parts::current(tree, root)?;
        return Some(SliderReading {
            values: model.values().to_vec(),
            min: model.min(),
            max: model.max(),
            step: model.step(),
            large_step: model.large_step(),
            disabled: parts::disabled(tree, root, config),
            orientation: config.orientation,
            thumbs: tree.binding::<parts::Parts>(root)?.thumbs.clone(),
        });
    }
    let props = custom(tree, id)?;
    let headless = model(props);
    let state = headless.state();
    let large = SliderValues::new(state.min, state.max, state.step, &[]).large_step();
    Some(SliderReading {
        values: vec![state.value],
        min: state.min,
        max: state.max,
        step: state.step,
        large_step: large,
        disabled: state.disabled,
        orientation: Orientation::Horizontal,
        thumbs: Vec::new(),
    })
}

fn custom(tree: &AppTree, id: NodeId) -> Option<&serde_json::Value> {
    match &tree.get(id)?.kind {
        NodeKind::Custom { type_name, props } if type_name == "slider" && props.is_object() => {
            Some(props)
        }
        _ => None,
    }
}

/// The range of a `"slider"` custom node, for its retained paint and input.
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

/// Declare the state of a `"slider"` custom node that a view pushes by hand.
pub fn keep_custom_value(tree: &mut AppTree, id: NodeId) {
    tree.set_facts(id, &FACTS);
    // The view may have moved the range or the step.
    tree.set_before_compare(id, |_, _, kind| {
        if let NodeKind::Custom { props, .. } = kind {
            props["value"] = json!(model(props).state().value);
        }
    });
}

/// Change one thumb: `id`'s own, else the one `choose` picks of `id`'s slider.
/// A node that is no slider, or a disabled one, is left as it is.
fn change(
    tree: &mut AppTree,
    id: NodeId,
    choose: impl FnOnce(&SliderValues) -> usize,
    apply: impl FnOnce(&mut SliderValues, usize),
) {
    if let Some(root) = parts::root_of(tree, id) {
        let thumb = tree
            .binding::<parts::Parts>(root)
            .and_then(|parts| parts.thumbs.iter().position(|&thumb| thumb == id));
        parts::update(tree, root, |model| {
            let index = thumb.unwrap_or_else(|| choose(model));
            apply(model, index);
        });
        return;
    }
    let Some(props) = custom(tree, id) else {
        return;
    };
    let headless = model(props);
    if headless.is_disabled() {
        return;
    }
    let state = headless.state();
    let mut values = SliderValues::new(state.min, state.max, state.step, &[state.value]);
    apply(&mut values, 0);
    // Only `value` is written, so that other properties stay.
    let mut props = props.clone();
    props["value"] = json!(values.values()[0]);
    tree.set_custom_props(id, &props);
}

fn used(model: &SliderValues) -> usize {
    model.last_used().unwrap_or(0)
}

fn key(tree: &mut AppTree, id: NodeId, key: &str) {
    change(tree, id, used, |model, i| {
        model.key(i, key, false);
    });
}

/// A host calls this when `thumb` takes the focus, which lays it on top of one
/// with the same value.
pub fn focus_thumb(tree: &mut AppTree, thumb: NodeId) {
    change(tree, thumb, used, |model, i| model.mark_used(i));
}

/// Set a value, snapped to the step and no further than a neighbour. `id` is a
/// thumb, or a slider, of which the thumb used last moves (else the lowest).
/// The same holds for the functions below.
pub fn set_value(tree: &mut AppTree, id: NodeId, value: f32) {
    change(tree, id, used, |model, i| {
        model.set(i, value);
    });
}

/// Whether [`set_value`] would leave `thumb` at the value it has, for a host
/// that sends the value on as [`ViewEvent::Value`], which would step instead.
#[doc(hidden)]
pub fn snaps_to_present(tree: &AppTree, thumb: NodeId, value: f32) -> bool {
    let Some(root) = parts::root_of(tree, thumb) else {
        return false;
    };
    let index = tree
        .binding::<parts::Parts>(root)
        .and_then(|parts| parts.thumbs.iter().position(|&id| id == thumb));
    parts::current(tree, root)
        .zip(index)
        .is_some_and(|((_, model), index)| model.values().get(index) == Some(&model.snap(value)))
}

/// Set a value from a fraction of the range. Of a slider with several thumbs,
/// the nearest one moves.
pub fn set_fraction(tree: &mut AppTree, id: NodeId, fraction: f32) {
    let fraction = fraction.clamp(0.0, 1.0);
    let nearest = |model: &SliderValues| {
        (0..model.values().len())
            .rev()
            .min_by(|&a, &b| {
                let distance = |i| (model.fraction(i) - fraction).abs();
                distance(a).total_cmp(&distance(b))
            })
            .unwrap_or(0)
    };
    change(tree, id, nearest, |model, i| {
        model.set(i, model.min() + fraction * (model.max() - model.min()));
    });
}

/// One step up.
pub fn increment(tree: &mut AppTree, id: NodeId) {
    key(tree, id, "ArrowRight");
}

/// One step down.
pub fn decrement(tree: &mut AppTree, id: NodeId) {
    key(tree, id, "ArrowLeft");
}

/// A large step up.
pub fn page_increment(tree: &mut AppTree, id: NodeId) {
    key(tree, id, "PageUp");
}

/// A large step down.
pub fn page_decrement(tree: &mut AppTree, id: NodeId) {
    key(tree, id, "PageDown");
}

/// To `min`, or to the neighbour below.
pub fn jump_to_min(tree: &mut AppTree, id: NodeId) {
    key(tree, id, "Home");
}

/// To `max`, or to the neighbour above.
pub fn jump_to_max(tree: &mut AppTree, id: NodeId) {
    key(tree, id, "End");
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;

    fn mounted(slider: Slider) -> (Mikui, NodeId) {
        let app = Mikui::new().child(slider);
        let id = app.tree().get(app.tree().root()).unwrap().children[0];
        (app, id)
    }

    fn value(tree: &AppTree, id: NodeId) -> f32 {
        read(tree, id).expect("a slider").values[0]
    }

    #[test]
    fn slider_lowers_to_elements_with_its_construction_time_state() {
        let (app, id) = mounted(
            Slider::new()
                .min(0.0)
                .max(10.0)
                .step(1.0)
                .value(4.0)
                .disabled(false),
        );
        assert!(!app
            .tree()
            .nodes()
            .any(|node| matches!(node.kind, NodeKind::Custom { .. })));
        let found = read(app.tree(), id).unwrap();
        assert_eq!(
            (found.min, found.max, found.step, found.disabled),
            (0.0, 10.0, 1.0, false)
        );
        assert_eq!((found.values, found.thumbs.len()), (vec![4.0], 1));
    }

    #[test]
    fn construction_time_value_is_snapped_through_the_headless_guards() {
        let (app, id) = mounted(Slider::new().min(0.0).max(10.0).step(3.0).value(5.0));
        // Nearest multiple of 3 from 0: 6, not the raw 5.
        assert_eq!(value(app.tree(), id), 6.0);
    }

    #[test]
    fn set_value_clamps_and_writes_back_to_the_tree() {
        let (mut app, id) = mounted(Slider::new().min(0.0).max(1.0).step(0.25).value(0.0));
        // Nearest multiple of 0.25 to 0.6 is 0.5.
        set_value(app.tree_mut(), id, 0.6);
        assert_eq!(value(app.tree(), id), 0.5);
        set_value(app.tree_mut(), id, 5.0);
        assert_eq!(value(app.tree(), id), 1.0, "must clamp at max");
    }

    #[test]
    fn increment_and_decrement_step_and_clamp() {
        let (mut app, id) = mounted(Slider::new().min(0.0).max(1.0).step(0.5).value(0.0));
        increment(app.tree_mut(), id);
        assert_eq!(value(app.tree(), id), 0.5);
        increment(app.tree_mut(), id);
        increment(app.tree_mut(), id);
        assert_eq!(value(app.tree(), id), 1.0, "must clamp at max");
        decrement(app.tree_mut(), id);
        assert_eq!(value(app.tree(), id), 0.5);
    }

    #[test]
    fn jump_to_min_and_max_and_page_steps() {
        let (mut app, id) = mounted(Slider::new().min(0.0).max(10.0).step(1.0).value(0.0));
        page_increment(app.tree_mut(), id);
        assert_eq!(value(app.tree(), id), 10.0);
        jump_to_min(app.tree_mut(), id);
        assert_eq!(value(app.tree(), id), 0.0);
        jump_to_max(app.tree_mut(), id);
        assert_eq!(value(app.tree(), id), 10.0);
        page_decrement(app.tree_mut(), id);
        assert_eq!(value(app.tree(), id), 0.0);
    }

    #[test]
    fn set_fraction_round_trips_against_the_range() {
        let (mut app, id) = mounted(Slider::new().min(0.0).max(10.0).step(0.1).value(0.0));
        set_fraction(app.tree_mut(), id, 0.5);
        assert!((value(app.tree(), id) - 5.0).abs() < 0.2);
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
        assert_eq!(custom(app.tree(), id).unwrap()["x"], json!(5.0));
    }

    #[test]
    fn mutation_on_a_disabled_slider_is_a_no_op() {
        let (mut app, id) = mounted(Slider::new().min(0.0).max(1.0).value(0.5).disabled(true));
        increment(app.tree_mut(), id);
        assert_eq!(value(app.tree(), id), 0.5);
    }

    #[test]
    fn mutation_on_a_non_slider_node_is_a_no_op() {
        let mut app = Mikui::new().child(super::super::Badge::new("x"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        // Must not panic even though the node is no slider.
        increment(app.tree_mut(), id);
    }
}
