//! The Slider as elements, which `Slider`, `RangeSlider` and
//! `ControlledProgress` share: root > control > track > range, with the thumbs
//! as children of the control, after the track.
//!
//! The root keeps what the view gave ([`Config`]) and what a user did
//! ([`State`]). [`project`] writes the elements from both.

use crate::{
    components::view_input::{Passive, VerticalDrag, ViewEvent, ViewInput},
    headless::{SliderTrack, SliderValues},
};
use mikui_runtime::{
    view_geometry::{
        Along, AlongPart, ElementAttributes, FullHeight, FullWidth, GroupOpacity, OnTop, OutOfFlow,
        ViewGeometry,
    },
    AccessRole, AccessSemantics, AppTree, ClassParseError, Direction, NodeId, NodeKind,
};
use mikui_style::element::{HoverRing, Outline, Paint, Radius, Surface};
use mikui_style::measured::shadcn_nova::slider::{self as measured, Orientation};

/// The text of a `RangeSlider`'s output.
pub(crate) type Format = fn([f32; 2]) -> String;

/// What the view gave.
#[derive(Clone)]
pub(crate) struct Config {
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub large_step: Option<f32>,
    /// The start values.
    pub values: Vec<f32>,
    pub orientation: Orientation,
    pub label: String,
    pub thumb_labels: Vec<String>,
    pub disabled: bool,
    pub id: Option<String>,
    pub invalid: bool,
    /// `RangeSlider`: a thumb's limits are its neighbours, and an unnamed one
    /// is the slider's minimum or maximum.
    pub range: bool,
    /// The root is the group that carries the label.
    pub group: bool,
    pub output: Option<Format>,
}

impl PartialEq for Config {
    fn eq(&self, other: &Self) -> bool {
        let fields = |c: &Self| {
            (
                [c.min, c.max, c.step],
                c.large_step,
                c.values.clone(),
                c.orientation,
                [c.disabled, c.invalid, c.range, c.group],
            )
        };
        fields(self) == fields(other)
            && self.label == other.label
            && self.thumb_labels == other.thumb_labels
            && self.id == other.id
            && match (self.output, other.output) {
                (Some(a), Some(b)) => std::ptr::fn_addr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            }
    }
}

impl Config {
    pub fn model(&self) -> SliderValues {
        SliderValues::new(self.min, self.max, self.step, &self.values)
            .with_large_step(self.large_step.unwrap_or_default())
    }
}

/// What a user did.
#[derive(Clone, PartialEq)]
pub(crate) struct State {
    values: Vec<f32>,
    last_used: Option<usize>,
    held: Option<(usize, f32)>,
}

impl From<&SliderValues> for State {
    fn from(model: &SliderValues) -> Self {
        Self {
            values: model.values().to_vec(),
            last_used: model.last_used(),
            held: model.held(),
        }
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct Parts {
    pub control: NodeId,
    pub track: NodeId,
    pub range: NodeId,
    pub thumbs: Vec<NodeId>,
    pub output: Option<NodeId>,
    /// The node with the [`ViewInput`], the root or one above it.
    pub owner: NodeId,
}

impl mikui_runtime::reconcile::RemapIds for Parts {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        Self {
            control: ids.node(self.control),
            track: ids.node(self.track),
            range: ids.node(self.range),
            thumbs: self.thumbs.iter().map(|&id| ids.node(id)).collect(),
            output: self.output.map(|id| ids.node(id)),
            owner: ids.node(self.owner),
        }
    }
}

/// On an owner that is above the slider's root.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Owned(pub NodeId);

impl mikui_runtime::reconcile::RemapIds for Owned {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        Self(ids.node(self.0))
    }
}

/// The root of the slider that `id` is, owns or is a thumb of.
pub(crate) fn root_of(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    if let Some(root) = held_at(tree, id) {
        return Some(root);
    }
    let root = tree.get(tree.get(id)?.parent?)?.parent?;
    tree.binding::<Parts>(root)?
        .thumbs
        .contains(&id)
        .then_some(root)
}

/// The root of the slider whose root or owner `id` is.
pub(crate) fn held_at(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    if tree.binding::<Parts>(id).is_some() {
        return Some(id);
    }
    tree.binding::<Owned>(id).map(|owned| owned.0)
}

/// The config and the model of the slider at `root`.
pub(crate) fn current(tree: &AppTree, root: NodeId) -> Option<(&Config, SliderValues)> {
    let config = tree.binding::<Config>(root)?;
    let mut model = config.model();
    if let Some(state) = tree.binding::<State>(root) {
        model.resume(&state.values, state.last_used, state.held);
    }
    Some((config, model))
}

pub(crate) fn disabled(tree: &AppTree, root: NodeId, config: &Config) -> bool {
    config.disabled || tree.inherits_disabled(root)
}

/// The track, range and thumb size across the axis.
fn thickness(orientation: Orientation) -> f32 {
    let size = match orientation {
        Orientation::Horizontal => measured::track_height(orientation),
        Orientation::Vertical => measured::track_width(orientation),
    };
    size.unwrap_or_default()
}

/// A thumb's size along the axis and across it.
fn thumb_size(orientation: Orientation) -> (f32, f32) {
    match orientation {
        Orientation::Horizontal => (measured::THUMB_WIDTH, measured::THUMB_HEIGHT),
        Orientation::Vertical => (measured::THUMB_HEIGHT, measured::THUMB_WIDTH),
    }
}

fn radius(radius: Radius, size: f32) -> f32 {
    match radius {
        Radius::Full => size / 2.,
        Radius::Px(radius) => radius,
    }
}

fn fill(fill: Paint, radius: f32) -> Surface {
    Surface {
        fill,
        radius,
        stroke: None,
    }
}

/// Add the elements below `root`, which is below or is `owner`.
pub(crate) fn mount(
    tree: &mut AppTree,
    root: NodeId,
    owner: NodeId,
    output: Option<NodeId>,
    config: Config,
) -> Result<Parts, ClassParseError> {
    let orientation = config.orientation;
    let vertical = orientation == Orientation::Vertical;
    // A spacing step of the class scale is 4px.
    let thick = thickness(orientation);
    let across = format!("w-{}", thick / 4.);
    let control = tree.push_view(
        root,
        if vertical {
            format!("slider-control flex flex-col items-center h-full {across}")
        } else {
            "slider-control flex items-center w-full".into()
        }
        .as_str(),
    )?;
    let track = tree.push_view(
        control,
        if vertical {
            format!("slider-track {across}")
        } else {
            "slider-track w-full".into()
        }
        .as_str(),
    )?;
    let range = tree.push_view(track, "slider-range")?;
    if vertical {
        tree.set_presentation(
            control,
            ViewGeometry {
                height: measured::control_min_height(orientation).map(|h| h as u32),
                fill: true,
                ..Default::default()
            },
        );
        tree.set_presentation(control, VerticalDrag);
        tree.set_presentation(root, FullHeight);
    } else {
        tree.set_presentation(root, FullWidth);
    }
    tree.set_presentation(
        track,
        ViewGeometry {
            height: (!vertical).then_some(thick as u32),
            fill: true,
            clip: true,
            ..Default::default()
        },
    );
    tree.set_presentation(track, Passive);
    tree.set_presentation(
        track,
        fill(measured::TRACK_FILL, radius(measured::TRACK_RADIUS, thick)),
    );
    tree.set_presentation(range, Passive);
    tree.set_presentation(range, fill(measured::RANGE_FILL, 0.));
    tree.set_presentation(range, OutOfFlow);

    tree.set_presentation(control, GroupOpacity);

    let (point, side) = thumb_size(orientation);
    let ring = measured::thumb_shadows(true, false).first();
    let count = config.model().values().len();
    let mut thumbs = Vec::with_capacity(count);
    for _ in 0..count {
        let thumb = tree.push_view(control, "slider-thumb")?;
        tree.set_presentation(thumb, OutOfFlow);
        tree.set_presentation(
            thumb,
            Surface {
                fill: measured::THUMB_FILL,
                radius: radius(measured::THUMB_RADIUS, point.min(side)),
                stroke: Some((measured::THUMB_BORDER_COLOR, measured::THUMB_BORDER_WIDTH)),
            },
        );
        if let Some(ring) = ring {
            tree.set_presentation(
                thumb,
                HoverRing(Outline {
                    color: ring.color,
                    width: ring.spread,
                }),
            );
        }
        thumbs.push(thumb);
    }

    let parts = Parts {
        control,
        track,
        range,
        thumbs,
        output,
        owner,
    };
    tree.set_binding(root, State::from(&config.model()));
    tree.set_binding(root, config);
    tree.set_binding(root, parts.clone());
    tree.declare_ids::<Parts>(root);
    if owner != root {
        tree.set_binding(owner, Owned(root));
        tree.declare_ids::<Owned>(owner);
    }
    project(tree, root);
    Ok(parts)
}

/// Keep what a user did, and everything written from it, when the view runs
/// again. A new range or step snaps the values; new start values are not taken
/// unless their number changed.
pub(crate) fn keep_across_runs(tree: &mut AppTree, root: NodeId) {
    let Some(parts) = tree.binding::<Parts>(root).cloned() else {
        return;
    };
    tree.declare_own::<State>(root);
    if let Some(output) = parts.output {
        // The view writes the start values: compare with what is shown.
        tree.set_before_compare(output, |live, id, kind| {
            if let (Some(NodeKind::Text(shown)), NodeKind::Text(text)) =
                (live.get(id).map(|node| &node.kind), kind)
            {
                text.content.clone_from(&shown.content);
            }
        });
    }
    tree.declare_own::<ViewInput>(parts.owner);
    let nodes = [root, parts.control, parts.track, parts.range];
    for id in nodes.into_iter().chain(parts.thumbs.iter().copied()) {
        tree.declare_own::<ElementAttributes>(id);
        tree.declare_own::<AccessSemantics>(id);
        tree.declare_own::<Along>(id);
        tree.declare_own::<OnTop>(id);
    }
    tree.set_after_run(parts.owner, |tree, owner, _| {
        let Some(root) = root_of(tree, owner) else {
            return;
        };
        let Some(parts) = tree.binding::<Parts>(root).cloned() else {
            return;
        };
        if let Some(mut input) = tree.binding::<ViewInput>(owner).cloned() {
            input.controls = controls(&parts);
            input.outputs = outputs(owner, &parts);
            input.drag_surface = Some(parts.control);
            input.observe_children = parts.control;
            if input.focus.is_some_and(|id| !input.controls.contains(&id)) {
                input.focus = None;
            }
            tree.set_binding(owner, input);
        }
        project(tree, root);
    });
}

fn controls(parts: &Parts) -> Vec<NodeId> {
    std::iter::once(parts.control)
        .chain(parts.thumbs.iter().copied())
        .collect()
}

fn outputs(owner: NodeId, parts: &Parts) -> Vec<NodeId> {
    let mut ids = vec![owner, parts.control, parts.track, parts.range];
    ids.extend(&parts.thumbs);
    ids.extend(parts.output);
    ids
}

/// The input of the slider at `root`, held by `parts.owner`.
pub(crate) fn bind_input(
    tree: &mut AppTree,
    root: NodeId,
    handle: fn(&mut AppTree, NodeId, ViewEvent<'_>, f32) -> bool,
) {
    let Some((config, parts)) = tree
        .binding::<Config>(root)
        .zip(tree.binding::<Parts>(root))
    else {
        return;
    };
    let owner = parts.owner;
    let controls = controls(parts);
    let interactive = if disabled(tree, root, config) {
        vec![]
    } else {
        controls.clone()
    };
    let input = ViewInput {
        interactive,
        controls,
        outputs: outputs(owner, parts),
        focus: None,
        interval: None,
        drag_surface: Some(parts.control),
        swipe_surface: None,
        observe_children: parts.control,
        projected_width: None,
        projected_children: vec![],
        handle,
    };
    tree.set_binding(owner, input);
    tree.declare_ids::<ViewInput>(owner);
}

/// The attributes every part carries. Each element's list is written once, so
/// that writing it again changes nothing.
fn attributes(slot: &str, orientation: &str, disabled: bool) -> Vec<(&'static str, String)> {
    let mut list = vec![
        ("data-slot", slot.to_owned()),
        ("data-orientation", orientation.to_owned()),
    ];
    if disabled {
        list.push(("data-disabled", String::new()));
    }
    list
}

/// Write the elements from the config and the model.
pub(crate) fn project(tree: &mut AppTree, root: NodeId) {
    let Some((config, model)) = current(tree, root) else {
        return;
    };
    let config = config.clone();
    let Some(parts) = tree.binding::<Parts>(root).cloned() else {
        return;
    };
    let disabled = disabled(tree, root, &config);
    let vertical = config.orientation == Orientation::Vertical;
    let orientation = if vertical { "vertical" } else { "horizontal" };
    tree.set_binding(root, State::from(&model));

    let mut list = attributes("slider", orientation, disabled);
    if config.group {
        list.push(("role", "group".into()));
        if !config.label.is_empty() {
            list.push(("aria-label", config.label.clone()));
        }
        tree.set_presentation(
            root,
            AccessSemantics {
                role: AccessRole::Group,
                name: (!config.label.is_empty()).then(|| config.label.clone()),
                disabled,
                ..Default::default()
            },
        );
    }
    if disabled {
        list.push(("aria-disabled", "true".into()));
    }
    tree.set_presentation(root, ElementAttributes(list));
    let mut list = attributes("slider-control", orientation, disabled);
    // The reference's control has no slot.
    list.remove(0);
    tree.set_presentation(parts.control, ElementAttributes(list));
    tree.declare_opacity(parts.control, measured::control_opacity(disabled));
    for (id, slot) in [(parts.track, "slider-track"), (parts.range, "slider-range")] {
        let list = attributes(slot, orientation, disabled);
        tree.set_presentation(id, ElementAttributes(list));
    }

    let (point, side) = thumb_size(config.orientation);
    let count = model.values().len();
    let along = |part, across| Along {
        vertical,
        part,
        point,
        across,
    };
    tree.set_presentation(
        parts.range,
        along(
            AlongPart::Span {
                from: (count > 1).then(|| model.fraction(0)),
                to: model.fraction(count - 1),
            },
            thickness(config.orientation),
        ),
    );
    for (index, &thumb) in parts.thumbs.iter().enumerate() {
        let value = model.values().get(index).copied().unwrap_or_default();
        let name = config
            .thumb_labels
            .get(index)
            .filter(|label| !label.is_empty())
            .cloned()
            .or_else(|| {
                (!config.label.is_empty()).then(|| {
                    if config.range {
                        let end = if index == 0 { "minimum" } else { "maximum" };
                        format!("{} {end}", config.label)
                    } else {
                        config.label.clone()
                    }
                })
            });
        let neighbour = |at: Option<usize>, end| {
            at.and_then(|at| model.values().get(at))
                .filter(|_| config.range)
                .copied()
                .unwrap_or(end)
        };
        let mut list = attributes("slider-thumb", orientation, disabled);
        list.extend([
            ("role", "slider".into()),
            ("tabindex", if disabled { "-1" } else { "0" }.into()),
            ("aria-disabled", disabled.to_string()),
            ("aria-orientation", orientation.into()),
            (
                "aria-valuemin",
                neighbour(index.checked_sub(1), model.min()).to_string(),
            ),
            (
                "aria-valuemax",
                neighbour(Some(index + 1), model.max()).to_string(),
            ),
            ("aria-valuenow", value.to_string()),
        ]);
        if let Some(name) = &name {
            list.push(("aria-label", name.clone()));
        }
        if count == 2 {
            let end = if index == 0 { "start" } else { "end" };
            list.push(("aria-valuetext", format!("{value} {end} range")));
        }
        if let Some(id) = config.id.as_ref().filter(|_| index == 0) {
            list.push(("id", id.clone()));
        }
        if config.invalid {
            list.push(("aria-invalid", "true".into()));
        }
        tree.set_presentation(thumb, ElementAttributes(list));
        tree.set_presentation(
            thumb,
            AccessSemantics {
                role: AccessRole::Slider,
                name,
                disabled,
                focusable: !disabled,
                ..Default::default()
            },
        );
        tree.set_presentation(thumb, along(AlongPart::Point(model.fraction(index)), side));
        tree.set_presentation(thumb, OnTop(model.last_used() == Some(index)));
    }
    if let (Some(output), Some(format), &[low, high]) =
        (parts.output, config.output, model.values())
    {
        tree.set_text(output, &format([low, high]));
    }
    if let Some(mut input) = tree.binding::<ViewInput>(parts.owner).cloned() {
        // An owner with more than the slider keeps its other targets.
        if input.drag_surface == Some(parts.control) {
            input.interactive = if disabled {
                input.focus = None;
                vec![]
            } else {
                controls(&parts)
            };
            tree.set_binding(parts.owner, input);
        }
    }
}

/// Change the config of a mounted slider and write its elements again.
pub(crate) fn reconfigure(tree: &mut AppTree, root: NodeId, change: impl FnOnce(&mut Config)) {
    let Some(mut config) = tree.binding::<Config>(root).cloned() else {
        return;
    };
    change(&mut config);
    tree.set_binding(root, config);
    project(tree, root);
}

/// Change the model of a mounted slider. A disabled one stays as it is.
pub(crate) fn update<T>(
    tree: &mut AppTree,
    root: NodeId,
    change: impl FnOnce(&mut SliderValues) -> T,
) -> Option<T> {
    let (config, mut model) = current(tree, root)?;
    if disabled(tree, root, config) {
        return None;
    }
    let result = change(&mut model);
    tree.set_binding(root, State::from(&model));
    project(tree, root);
    Some(result)
}

/// A value that differs from the thumb's and snaps back to it moves one step
/// its way: assistive technology may step by less than the slider does.
fn set_from_outside(model: &mut SliderValues, index: usize, value: f32) {
    match model.values().get(index) {
        Some(&shown) if value != shown && model.snap(value) == shown => {
            let key = if value > shown {
                "ArrowRight"
            } else {
                "ArrowLeft"
            };
            model.key(index, key, false);
        }
        _ => {
            model.set(index, value);
        }
    }
}

/// A drag on the control or a key on a thumb.
pub(crate) fn handle(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>) -> bool {
    let (Some((config, _)), Some(parts)) = (current(tree, root), tree.binding::<Parts>(root))
    else {
        return false;
    };
    let orientation = config.orientation;
    let (owner, control) = (parts.owner, parts.control);
    let thumbs = parts.thumbs.clone();
    let thumb = match event {
        ViewEvent::Drag {
            surface,
            fraction,
            width,
            start,
        } if surface == control => {
            let (length, _) = thumb_size(orientation);
            // The hit area is inset from the thumb's padding box.
            let reach = length / 2. - measured::THUMB_BORDER_WIDTH - measured::HIT_AREA_INSET.left;
            let track = SliderTrack {
                length: width,
                thumb: length,
                reach,
            };
            update(tree, root, |model| {
                if start {
                    model.press(fraction, track)
                } else {
                    model.drag(fraction, track)
                }
            })
            .flatten()
        }
        ViewEvent::Value(id, value) => {
            thumbs
                .iter()
                .position(|&thumb| thumb == id)
                .filter(|&index| {
                    update(tree, root, |model| set_from_outside(model, index, value)).is_some()
                })
        }
        ViewEvent::Key(id, key) => {
            let rtl = tree.direction(id) == Direction::Rtl;
            thumbs
                .iter()
                .position(|&thumb| thumb == id)
                .filter(|&index| {
                    update(tree, root, |model| model.key(index, key, rtl)) == Some(true)
                })
        }
        _ => None,
    };
    let Some(index) = thumb else {
        return false;
    };
    // A value from outside moves no focus.
    if matches!(event, ViewEvent::Value(..)) {
        return true;
    }
    if let Some(mut input) = tree.binding::<ViewInput>(owner).cloned() {
        input.focus = thumbs.get(index).copied();
        tree.set_binding(owner, input);
    }
    true
}
