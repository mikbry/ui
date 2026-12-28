//! Lower a progressbar into ordinary text and proportional track segments.
use super::Progress;
use crate::{
    components::view_input::{DelayedTick, InlineElement, Passive, ViewEvent, ViewInput},
    headless::progress::{progress_name, semantics, status_text, ProgressModel, ProgressState},
};
use mikui_runtime::{
    view_geometry::{ElementAttributes, ViewGeometry},
    AppTree, ClassParseError, Direction, NodeId, StyleClass, TextVariant,
};
use mikui_style::progress::{self as style, ProgressRecipe};
use std::time::Duration;

pub(super) struct Options {
    pub min: f32,
    pub label: Option<String>,
    pub show_value: bool,
    pub width_percent: u8,
    pub max_width: Option<u32>,
    pub direction: Option<Direction>,
    pub arabic_digits: bool,
    pub delayed: Option<(Duration, Option<f32>)>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            min: 0.,
            label: None,
            show_value: false,
            width_percent: 100,
            max_width: None,
            direction: None,
            arabic_digits: false,
            delayed: None,
        }
    }
}

#[derive(Clone, PartialEq)]
struct Parts {
    bar: NodeId,
    indicator: NodeId,
    remainder: NodeId,
    readout: Option<NodeId>,
    name: String,
    disabled: bool,
    arabic_digits: bool,
    model: ProgressModel,
    motion: Option<style::FillTransition>,
}

#[derive(Clone, Copy, PartialEq)]
struct Owner(NodeId);

impl mikui_runtime::reconcile::RemapIds for Owner {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        Self(ids.node(self.0))
    }
}

impl mikui_runtime::reconcile::RemapIds for Parts {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        Self {
            bar: ids.node(self.bar),
            indicator: ids.node(self.indicator),
            remainder: ids.node(self.remainder),
            readout: self.readout.map(|id| ids.node(id)),
            ..self.clone()
        }
    }
}

impl Parts {
    fn outputs(&self) -> Vec<NodeId> {
        let mut ids = vec![self.bar, self.indicator, self.remainder];
        ids.extend(self.readout);
        ids
    }
}

pub(super) fn lower(
    tree: &mut AppTree,
    parent: NodeId,
    progress: &Progress,
    options: &Options,
) -> Result<NodeId, ClassParseError> {
    let style = style::progress();
    let class = StyleClass::from_str(format!("{} {}", style.root, progress.class));
    let authored = class.parse()?;
    let centered = options.width_percent < 100;
    let slot = if centered {
        let frame = tree.push_view(parent, style.compact_frame)?;
        tree.set_presentation(frame, Passive);
        tree.set_presentation(
            frame,
            ViewGeometry {
                full_width: true,
                ..Default::default()
            },
        );
        frame
    } else {
        parent
    };
    if centered {
        frame_spacer(tree, slot, &style, options.width_percent)?;
    }
    let bar = tree.push_view_unchecked(slot, class);
    if centered {
        frame_spacer(tree, slot, &style, options.width_percent)?;
    }
    let owner = if centered { slot } else { bar };
    tree.set_direction(bar, options.direction);
    tree.set_presentation(bar, Passive);
    tree.set_presentation(
        bar,
        ViewGeometry {
            gap: Some(style.gap),
            max_width: options.max_width,
            full_width: !centered && authored.width.is_none(),
            fill: centered,
            grow: centered.then_some(u16::from(options.width_percent) * 2),
            ..Default::default()
        },
    );
    let model = ProgressModel::new(
        ProgressState::range(progress.value, options.min, progress.max),
        options.delayed.map(|(_, value)| value),
    );
    let readout = lower_caption(tree, bar, options, &style)?;
    let track = tree.push_view(bar, style.track)?;
    part(tree, track, "progress-track");
    tree.set_presentation(track, style.background);
    tree.set_presentation(
        track,
        ViewGeometry {
            height: Some(style.height),
            full_width: true,
            clip: true,
            ..Default::default()
        },
    );
    let indicator = tree.push_view(track, style.part)?;
    part(tree, indicator, "progress-indicator");
    tree.set_presentation(indicator, style.indicator);
    let remainder = tree.push_view(track, style.part)?;
    tree.set_presentation(remainder, Passive);
    let parts = Parts {
        bar,
        indicator,
        remainder,
        readout,
        name: progress_name(Some(&progress.name)).into(),
        disabled: progress.disabled,
        arabic_digits: options.arabic_digits,
        model,
        motion: None,
    };
    project(tree, &parts);
    tree.set_binding(bar, Owner(owner));
    tree.declare_ids::<Owner>(bar);
    if let Some((delay, _)) = options.delayed {
        tree.set_binding(
            owner,
            ViewInput {
                controls: vec![],
                interactive: vec![],
                focus: None,
                drag_surface: None,
                swipe_surface: None,
                outputs: parts.outputs(),
                interval: None,
                observe_children: owner,
                projected_width: None,
                projected_children: vec![],
                handle: input,
            },
        );
        tree.declare_ids::<crate::components::view_input::ViewInput>(owner);
        DelayedTick::request_passive(tree, owner, delay);
    }
    tree.set_binding(owner, parts);
    tree.declare_ids::<Parts>(owner);
    Ok(owner)
}

fn frame_spacer(
    tree: &mut AppTree,
    parent: NodeId,
    style: &ProgressRecipe,
    percent: u8,
) -> Result<(), ClassParseError> {
    let spacer = tree.push_view(parent, style.part)?;
    tree.set_presentation(spacer, Passive);
    tree.set_presentation(
        spacer,
        ViewGeometry {
            fill: true,
            grow: Some(u16::from(100 - percent)),
            ..Default::default()
        },
    );
    Ok(())
}

fn lower_caption(
    tree: &mut AppTree,
    root: NodeId,
    options: &Options,
    style: &ProgressRecipe,
) -> Result<Option<NodeId>, ClassParseError> {
    if options.label.is_none() && !options.show_value {
        return Ok(None);
    }
    let row = tree.push_view(root, style.row)?;
    tree.set_presentation(row, Passive);
    tree.set_presentation(
        row,
        ViewGeometry {
            full_width: true,
            gap: Some(style.gap),
            ..Default::default()
        },
    );
    if let Some(label) = &options.label {
        let text = tree.push_text(row, label, TextVariant::Body, style.label)?;
        part(tree, text, "progress-label");
        tree.set_presentation(text, InlineElement::Span);
        tree.set_presentation(text, style.caption_rhythm);
    }
    if !options.show_value {
        return Ok(None);
    }
    let spacer = tree.push_view(row, style.part)?;
    tree.set_presentation(spacer, Passive);
    tree.set_presentation(
        spacer,
        ViewGeometry {
            fill: true,
            ..Default::default()
        },
    );
    let value = tree.push_text(row, "", TextVariant::Body, style.value)?;
    part(tree, value, "progress-value");
    tree.set_presentation(value, InlineElement::Span);
    tree.set_presentation(value, style.caption_rhythm);
    Ok(Some(value))
}

fn part(tree: &mut AppTree, id: NodeId, slot: &'static str) {
    tree.set_presentation(id, Passive);
    tree.set_presentation(id, ElementAttributes(vec![("data-slot", slot.into())]));
}

fn project(tree: &mut AppTree, parts: &Parts) {
    let state = parts.model.current;
    let status = status_text(state, parts.arabic_digits);
    let fraction = parts
        .motion
        .map(|m| m.fraction())
        .or_else(|| state.fraction())
        .unwrap_or_default();
    let filled = (fraction * f32::from(u16::MAX)).round() as u16;
    let recipe = style::progress();
    tree.set_presentation(parts.indicator, recipe.indicator_radii(filled == u16::MAX));
    let height = recipe.height;
    for (id, grow) in [
        (parts.indicator, filled),
        (parts.remainder, u16::MAX - filled),
    ] {
        tree.set_presentation(
            id,
            ViewGeometry {
                fill: true,
                grow: Some(grow),
                height: Some(height),
                ..Default::default()
            },
        );
    }
    if let Some(readout) = parts.readout {
        if parts.arabic_digits
            && state.value().is_some()
            && tree.direction(readout) == Direction::Rtl
        {
            // A standalone number has no strong character. Give the text
            // shaper its Arabic base direction without reversing the digits.
            tree.set_text(readout, &format!("\u{061c}{status}"));
        } else {
            tree.set_text(readout, &status);
        }
    }
    tree.set_presentation(parts.bar, semantics(&parts.name, &status, parts.disabled));
    let mut attrs = vec![
        ("data-slot", "progress".into()),
        ("role", "progressbar".into()),
        ("aria-label", parts.name.clone()),
        ("aria-valuemin", state.min().to_string()),
        ("aria-valuemax", state.max().to_string()),
        ("aria-valuetext", status),
    ];
    if let Some(value) = state.value() {
        attrs.push(("aria-valuenow", value.to_string()));
    }
    if parts.disabled {
        attrs.push(("aria-disabled", "true".into()));
    }
    tree.set_presentation(parts.bar, ElementAttributes(attrs));
}

/// The ordinary parts whose presentation may change when the value changes.
/// Accepts the mounted Progress root or its named progressbar part.
pub fn outputs(tree: &AppTree, root: NodeId) -> Vec<NodeId> {
    let owner = tree.binding::<Owner>(root).map_or(root, |owner| owner.0);
    tree.binding::<Parts>(owner)
        .map_or_else(Vec::new, Parts::outputs)
}

/// Update a mounted composed Progress, clamping the value to its range.
/// An explicit update takes precedence over a previously scheduled value.
pub fn set_value(tree: &mut AppTree, root: NodeId, value: impl Into<Option<f32>>) -> bool {
    update(tree, root, None, |model| model.set_value(value.into()))
}

fn input(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    matches!(event, ViewEvent::Tick) && tick(tree, root, root)
}

pub(super) fn set_controlled_value(tree: &mut AppTree, owner: NodeId, bar: NodeId, value: f32) {
    update(tree, bar, Some(owner), |model| model.set_value(Some(value)));
}

pub(super) fn tick(tree: &mut AppTree, owner: NodeId, root: NodeId) -> bool {
    let Some(mut parts) = tree.binding::<Parts>(root).cloned() else {
        return false;
    };
    let Some(mut motion) = parts.motion else {
        return update(tree, root, Some(owner), ProgressModel::advance);
    };
    let elapsed = tree
        .binding::<DelayedTick>(owner)
        .map_or_else(|| motion.next_frame(), DelayedTick::elapsed);
    parts.motion = if !crate::animation::reduced_motion() && motion.advance(elapsed) {
        DelayedTick::continue_after(tree, owner, motion.next_frame());
        Some(motion)
    } else {
        None
    };
    project(tree, &parts);
    tree.set_binding(root, parts);
    true
}

fn update(
    tree: &mut AppTree,
    root: NodeId,
    timer: Option<NodeId>,
    update: impl FnOnce(&mut ProgressModel),
) -> bool {
    let owner = tree.binding::<Owner>(root).map_or(root, |owner| owner.0);
    let Some(mut parts) = tree.binding::<Parts>(owner).cloned() else {
        return false;
    };
    let previous = parts.model.current;
    update(&mut parts.model);
    let changed = parts.model.current != previous;
    let interrupted = parts.motion.is_some() && timer.is_none();
    if changed || interrupted {
        let start = parts
            .motion
            .take()
            .map(|m| m.fraction())
            .or_else(|| previous.fraction());
        if let (Some(timer), Some(from), Some(to)) = (timer, start, parts.model.current.fraction())
        {
            if from != to && !crate::animation::reduced_motion() {
                let motion = style::FillTransition::new(from, to);
                DelayedTick::continue_after(tree, timer, motion.next_frame());
                parts.motion = Some(motion);
            }
        }
        project(tree, &parts);
    }
    tree.set_binding(owner, parts);
    changed || interrupted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::{AccessRole, NodeKind};

    fn root(tree: &AppTree) -> NodeId {
        tree.get(tree.root()).unwrap().children[0]
    }

    fn attr<'a>(tree: &'a AppTree, node: NodeId, key: &str) -> Option<&'a str> {
        tree.presentation::<ElementAttributes>(node)?
            .0
            .iter()
            .find_map(|(name, value)| (*name == key).then_some(value.as_str()))
    }

    #[test]
    fn localized_label_and_range_follow_updates_on_the_same_nodes() {
        let mut app = Mikui::new().child(
            Progress::new("تقدم الرفع")
                .direction(Direction::Rtl)
                .min(10.)
                .max(110.)
                .value(66.)
                .label("تقدم الرفع")
                .show_value(true)
                .arabic_digits(true)
                .max_width_sm(),
        );
        let tree = app.tree_mut();
        let root = root(tree);
        assert_eq!(tree.direction(root), Direction::Rtl);
        assert_eq!(
            tree.presentation::<ViewGeometry>(root).unwrap().max_width,
            Some(384)
        );
        let nodes = outputs(tree, root);
        let [bar, indicator, remainder, readout] = nodes[..] else {
            panic!("expected named bar parts")
        };
        let semantics = mikui_runtime::tree_access_semantics(tree, tree.get(bar).unwrap());
        assert_eq!(semantics.role, AccessRole::ProgressBar);
        assert_eq!(semantics.name.as_deref(), Some("تقدم الرفع"));
        assert!(!semantics.focusable);
        assert!(semantics.actions.is_empty());
        assert_eq!(attr(tree, bar, "aria-valuenow"), Some("66"));
        assert_eq!(attr(tree, bar, "aria-valuemin"), Some("10"));
        assert_eq!(attr(tree, bar, "aria-valuemax"), Some("110"));
        assert_eq!(attr(tree, bar, "aria-valuetext"), Some("٥٦%"));
        assert!(
            matches!(&tree.get(readout).unwrap().kind, NodeKind::Text(text) if text.content == "\u{061c}٥٦%")
        );
        assert!(set_value(tree, bar, -40.));
        assert_eq!(attr(tree, bar, "aria-valuenow"), Some("10"));
        assert_eq!(
            tree.presentation::<ViewGeometry>(indicator).unwrap().grow,
            Some(0)
        );
        assert!(set_value(tree, bar, 140.));
        assert_eq!(attr(tree, bar, "aria-valuenow"), Some("110"));
        assert_eq!(
            tree.presentation::<ViewGeometry>(remainder).unwrap().grow,
            Some(0)
        );
        assert!(set_value(tree, bar, None));
        assert_eq!(attr(tree, bar, "aria-valuenow"), None);
        assert_eq!(attr(tree, bar, "aria-valuetext"), Some("In progress"));
        assert_eq!(outputs(tree, root), nodes);
    }

    #[test]
    fn compact_preview_starts_with_a_single_retained_tick() {
        let mut app = Mikui::new().child(
            Progress::new("Preview")
                .value(13.)
                .compact()
                .value_after(Duration::from_millis(500), 66.),
        );
        let tree = app.tree_mut();
        let root = root(tree);
        let parts = outputs(tree, root);
        let bar = parts[0];
        assert_eq!(attr(tree, bar, "aria-valuenow"), Some("13"));
        let children = &tree.get(root).unwrap().children;
        let shares = children
            .iter()
            .map(|&id| tree.presentation::<ViewGeometry>(id).unwrap().grow.unwrap())
            .collect::<Vec<_>>();
        assert_eq!(shares, [40, 120, 40]);
        let ticket = DelayedTick::take(tree, root).unwrap();
        assert_eq!(ticket.delay, Duration::from_millis(500));
        assert!(ticket.current(tree, root));
        assert!(DelayedTick::take(tree, root).is_none());
        assert!(ViewInput::dispatch(tree, root, ViewEvent::Tick, 840.));
        assert_eq!(attr(tree, bar, "aria-valuenow"), Some("66"));
        let displayed = |tree: &AppTree| {
            f32::from(
                tree.presentation::<ViewGeometry>(parts[1])
                    .unwrap()
                    .grow
                    .unwrap(),
            ) / f32::from(u16::MAX)
        };
        if let Some(frame) = DelayedTick::take(tree, root) {
            assert!((displayed(tree) - 0.13).abs() < 0.001);
            frame.record_elapsed(Duration::from_millis(75));
            assert!(ViewInput::dispatch(tree, root, ViewEvent::Tick, 840.));
            assert!((0.13..0.66).contains(&displayed(tree)));
            let frame = DelayedTick::take(tree, root).unwrap();
            frame.record_elapsed(Duration::from_millis(75));
            assert!(ViewInput::dispatch(tree, root, ViewEvent::Tick, 840.));
        }
        assert!((displayed(tree) - 0.66).abs() < 0.001);
        assert!(DelayedTick::take(tree, root).is_none());
        assert!(!ViewInput::dispatch(tree, root, ViewEvent::Tick, 840.));
        assert_eq!(outputs(tree, bar), parts);
    }

    #[test]
    fn disabled_progress_advances_its_timer_and_indicator_with_either_width() {
        for compact in [false, true] {
            let progress = Progress::new("Upload")
                .disabled(true)
                .value(13.)
                .value_after(Duration::from_millis(500), 66.);
            let mut app = Mikui::new().child(if compact {
                progress.compact()
            } else {
                progress
            });
            let tree = app.tree_mut();
            let owner = root(tree);
            let parts = outputs(tree, owner);
            let (bar, indicator) = (parts[0], parts[1]);
            assert_eq!(attr(tree, bar, "aria-disabled"), Some("true"));
            assert_eq!(attr(tree, bar, "aria-valuenow"), Some("13"));

            let ticket = DelayedTick::take(tree, owner).unwrap();
            assert_eq!(ticket.delay, Duration::from_millis(500));
            let fraction = |tree: &AppTree| {
                let grow = tree.presentation::<ViewGeometry>(indicator).unwrap().grow;
                f32::from(grow.unwrap()) / f32::from(u16::MAX)
            };
            assert!((fraction(tree) - 0.13).abs() < 0.001);
            assert!(ViewInput::dispatch(tree, owner, ViewEvent::Tick, 840.));
            assert_eq!(attr(tree, bar, "aria-valuenow"), Some("66"));

            if let Some(frame) = DelayedTick::take(tree, owner) {
                frame.record_elapsed(Duration::from_millis(75));
                assert!(ViewInput::dispatch(tree, owner, ViewEvent::Tick, 840.));
                assert!((0.13..0.66).contains(&fraction(tree)));
                let final_frame = DelayedTick::take(tree, owner).unwrap();
                final_frame.record_elapsed(Duration::from_millis(75));
                assert!(ViewInput::dispatch(tree, owner, ViewEvent::Tick, 840.));
            }
            assert!((fraction(tree) - 0.66).abs() < 0.001);
            assert_eq!(attr(tree, bar, "aria-disabled"), Some("true"));
            assert!(DelayedTick::take(tree, owner).is_none());
            assert_eq!(outputs(tree, bar), parts);
        }
    }

    #[test]
    fn explicit_value_supersedes_a_pending_tick() {
        let mut app = Mikui::new().child(
            Progress::new("Upload")
                .value(13.)
                .value_after(Duration::from_millis(500), 66.),
        );
        let tree = app.tree_mut();
        let root = root(tree);
        assert!(DelayedTick::take(tree, root).is_some());
        assert!(set_value(tree, root, 21.));
        assert!(!ViewInput::dispatch(tree, root, ViewEvent::Tick, 320.));
        assert_eq!(attr(tree, root, "aria-valuenow"), Some("21"));
    }
}
