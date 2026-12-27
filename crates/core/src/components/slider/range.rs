//! A labelled range composed from ordinary text and interactive views.
use crate::{
    components::{
        view_input::{ViewEvent, ViewInput},
        Component, LowerToTree, LoweringRegistry,
    },
    headless::range_slider::RangeSlider as Model,
};
use mikui_runtime::{
    view_geometry::{ElementAttributes, ViewGeometry},
    AppTree, ClassParseError, Direction, NodeId, TextVariant,
};
use mikui_style::slider as style;

type Description = fn([f32; 2]) -> String;

pub struct RangeSlider {
    label: String,
    values: [f32; 2],
    min: f32,
    max: f32,
    step: f32,
    disabled: bool,
    description: Option<Description>,
    origin: crate::origin::Origin,
}

impl RangeSlider {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(label: impl Into<String>, values: [f32; 2]) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            label: label.into(),
            values,
            min: 0.,
            max: 100.,
            step: 1.,
            description: None,
            disabled: false,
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
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn description(mut self, format: Description) -> Self {
        self.description = Some(format);
        self
    }
}

#[derive(Clone, PartialEq)]
struct Parts {
    model: Model,
    disabled: bool,
    bars: [NodeId; 3],
    handles: [NodeId; 2],
    label: String,
    output: Option<NodeId>,
}
impl mikui_runtime::reconcile::RemapIds for Parts {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        Self {
            bars: self.bars.map(|id| ids.node(id)),
            handles: self.handles.map(|id| ids.node(id)),
            output: self.output.map(|id| ids.node(id)),
            ..self.clone()
        }
    }
}

#[derive(Clone, Copy)]
struct Format(Description);
impl PartialEq for Format {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::fn_addr_eq(self.0, other.0)
    }
}
impl Component for RangeSlider {}
impl LowerToTree for RangeSlider {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let root = tree.push_view(parent, style::GROUP)?;
        let disabled = self.disabled || tree.inherits_disabled(root);
        let model = Model::new(self.min, self.max, self.step, self.values);
        tree.set_presentation(
            root,
            ElementAttributes(vec![
                ("role", "group".into()),
                ("aria-label", self.label.clone()),
            ]),
        );
        tree.push_text(root, self.label.clone(), TextVariant::Body, style::TITLE)?;
        let output = if let Some(format) = self.description {
            let text = tree.push_text(
                root,
                format(model.values()),
                TextVariant::Body,
                style::DESCRIPTION,
            )?;
            tree.set_binding(text, Format(format));
            Some(text)
        } else {
            None
        };
        let track = tree.push_view(root, style::TRACK)?;
        tree.set_presentation(
            track,
            ElementAttributes(vec![
                ("data-slot", "slider-track".into()),
                ("tabindex", "-1".into()),
            ]),
        );
        let first = tree.push_view(track, style::BAR)?;
        let lower = tree.push_view(track, style::THUMB)?;
        let middle = tree.push_view(track, style::BAR)?;
        let upper = tree.push_view(track, style::THUMB)?;
        let last = tree.push_view(track, style::BAR)?;
        let parts = Parts {
            model,
            disabled,
            bars: [first, middle, last],
            handles: [lower, upper],
            label: self.label.clone(),
            output,
        };
        for bar in parts.bars {
            tree.set_presentation(bar, style::bar(bar == middle));
        }
        for handle in parts.handles {
            tree.set_presentation(handle, style::thumb());
        }
        project(tree, &parts);
        if disabled {
            tree.declare_opacity(root, style::DISABLED_OPACITY);
            return Ok(root);
        }
        let controls = vec![track, lower, upper];
        let outputs = parts
            .bars
            .into_iter()
            .chain(parts.handles)
            .chain(output)
            .collect();
        tree.set_binding(root, parts);
        tree.declare_ids::<Parts>(root);
        tree.set_binding(
            root,
            ViewInput {
                controls: controls.clone(),
                interactive: controls,
                outputs,
                focus: None,
                interval: None,
                drag_surface: Some(track),
                swipe_surface: None,
                observe_children: track,
                projected_width: None,
                projected_children: vec![],
                handle: input,
            },
        );
        tree.declare_ids::<crate::components::view_input::ViewInput>(root);
        Ok(root)
    }
}

fn project(tree: &mut AppTree, parts: &Parts) {
    let [low, high] = parts.model.values();
    let [min, max] = parts.model.bounds();
    let [start, end] = parts
        .model
        .fractions()
        .map(|f| (f * u16::MAX as f32).round() as u16);
    for (bar, grow) in parts
        .bars
        .into_iter()
        .zip([start, end - start, u16::MAX - end])
    {
        tree.set_presentation(
            bar,
            ViewGeometry {
                fill: true,
                grow: Some(grow),
                ..Default::default()
            },
        );
    }
    for (id, (name, value, lower, upper)) in parts
        .handles
        .into_iter()
        .zip([("minimum", low, min, high), ("maximum", high, low, max)])
    {
        tree.set_presentation(
            id,
            mikui_style::element::HoverRing(mikui_style::slider::THUMB_RING),
        );
        tree.set_presentation(
            id,
            ElementAttributes(vec![
                ("role", "slider".into()),
                ("tabindex", if parts.disabled { "-1" } else { "0" }.into()),
                ("aria-disabled", parts.disabled.to_string()),
                ("data-slot", "slider-thumb".into()),
                ("aria-label", format!("{} {name}", parts.label)),
                ("aria-valuemin", lower.to_string()),
                ("aria-valuemax", upper.to_string()),
                ("aria-valuenow", value.to_string()),
            ]),
        );
    }
    if let Some(output) = parts.output {
        if let Some(&Format(format)) = tree.binding::<Format>(output) {
            tree.set_text(output, &format([low, high]));
        }
    }
}

fn input(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    let Some(mut parts) = tree.binding::<Parts>(root).cloned() else {
        return false;
    };
    let Some(mut binding) = tree.binding::<ViewInput>(root).cloned() else {
        return false;
    };
    match event {
        ViewEvent::Drag {
            surface,
            fraction,
            width,
            start,
        } if binding.drag_surface == Some(surface) => {
            parts
                .model
                .drag(fraction, 2. * style::thumb().radius / width, start)
        }
        ViewEvent::Key(id, key) => {
            let Some(index) = parts.handles.iter().position(|&handle| handle == id) else {
                return false;
            };
            let key = match (tree.direction(id), key) {
                (Direction::Rtl, "ArrowLeft") => "ArrowRight",
                (Direction::Rtl, "ArrowRight") => "ArrowLeft",
                (_, key) => key,
            };
            if !parts.model.key(index, key) {
                return false;
            }
        }
        _ => return false,
    }
    binding.focus = Some(parts.handles[parts.model.active()]);
    project(tree, &parts);
    tree.set_binding(root, parts);
    tree.declare_ids::<Parts>(root);
    tree.set_binding(root, binding);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Mikui, View};
    use mikui_runtime::NodeKind;
    #[test]
    fn labelled_range_updates_text_semantics_and_weights() {
        let mut app = Mikui::new()
            .child(RangeSlider::new("Size", [20., 80.]).description(|[a, b]| format!("{a}-{b}")));
        let tree = app.tree_mut();
        let root = tree.get(tree.root()).unwrap().children[0];
        let parts = tree.binding::<Parts>(root).unwrap().clone();
        let surface = tree
            .binding::<ViewInput>(root)
            .unwrap()
            .drag_surface
            .unwrap();
        assert!(ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Drag {
                surface,
                width: 324.,
                fraction: (18. + 0.6 * 300.) / 324.,
                start: true
            },
            320.
        ));
        assert_eq!(
            ViewInput::focus_target(tree, surface),
            Some(parts.handles[1])
        );
        assert!(ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Key(parts.handles[0], "ArrowRight"),
            320.
        ));
        assert!(
            matches!(&tree.get(parts.output.unwrap()).unwrap().kind,NodeKind::Text(t) if t.content=="21-60")
        );
        assert!(tree
            .presentation::<ElementAttributes>(parts.handles[0])
            .unwrap()
            .0
            .contains(&("aria-valuemax", "60".into())));
        assert_eq!(
            parts
                .bars
                .map(|id| tree.presentation::<ViewGeometry>(id).unwrap().grow.unwrap())
                .into_iter()
                .sum::<u16>(),
            u16::MAX
        );
    }

    #[test]
    fn horizontal_keys_follow_the_live_inherited_direction() {
        let mut app = Mikui::new().child(
            View::new()
                .direction(Direction::Rtl)
                .child(RangeSlider::new("Size", [20., 80.])),
        );
        let tree = app.tree_mut();
        let parent = tree.get(tree.root()).unwrap().children[0];
        let root = tree.get(parent).unwrap().children[0];
        let lower = tree.binding::<Parts>(root).unwrap().handles[0];
        for (key, value) in [("ArrowLeft", 21.), ("ArrowRight", 20.), ("ArrowUp", 21.)] {
            assert!(ViewInput::dispatch(
                tree,
                root,
                ViewEvent::Key(lower, key),
                320.
            ));
            assert_eq!(
                tree.binding::<Parts>(root).unwrap().model.values(),
                [value, 80.]
            );
        }
        tree.set_direction(parent, Some(Direction::Ltr));
        assert!(ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Key(lower, "ArrowLeft"),
            320.
        ));
        assert_eq!(
            tree.binding::<Parts>(root).unwrap().model.values(),
            [20., 80.]
        );
    }
}
