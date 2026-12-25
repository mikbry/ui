//! Bind a read-only progress indicator to a single stepped slider.
//! One event updates the slider and its sibling outputs in the same projection.
use super::{composed, outputs, Progress};
use crate::{
    components::{
        slider::rail::{Model, Rail},
        view_input::{ViewEvent, ViewInput},
        Component, LowerToTree, LoweringRegistry, Slider, View,
    },
    headless::{progress_name, HeadlessComponent},
};
use mikui_runtime::{AppTree, ClassParseError, NodeId};
use std::{cell::RefCell, rc::Rc};

/// The slider supplies the initial value and range. The progress builder
/// provides the accessible name, optional label, value format and direction.
pub struct ControlledProgress {
    layout: View,
    model: Model,
    name: String,
    origin: crate::origin::Origin,
}

impl ControlledProgress {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(progress: Progress, slider: Slider) -> Self {
        let model = slider.model();
        let state = model.state();
        let name = progress_name(Some(&progress.name)).to_owned();
        let progress = progress.controlled_range(state.value, state.min, state.max);
        Self {
            origin: crate::origin::Origin::caller(),
            layout: Progress::controlled_layout(progress, slider.rail_root()),
            model: Model(Rc::new(RefCell::new(model))),
            name,
        }
    }
}

#[derive(Clone, PartialEq)]
struct Parts {
    progress: NodeId,
    slider: NodeId,
    rail: Rail,
    model: Model,
}

impl mikui_runtime::reconcile::RemapIds for Parts {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        Self {
            progress: ids.node(self.progress),
            slider: ids.node(self.slider),
            rail: self.rail.remap_ids(ids),
            model: self.model.clone(),
        }
    }
}

impl Component for ControlledProgress {}
impl LowerToTree for ControlledProgress {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let root = self.layout.lower_to_tree(tree, parent, registry)?;
        let children = &tree.get(root).expect("just mounted").children;
        let (progress, slider) = (children[0], children[1]);
        let rail = Rail::lower(tree, slider, self.name.clone(), mikui_style::slider::rail())?;
        let mut model = self.model.0.borrow_mut();
        if tree.inherits_disabled(root) {
            model.set_disabled(true);
        }
        rail.sync(tree, slider, &model, model.value().to_string());
        if model.is_disabled() {
            return Ok(root);
        }
        let controls = vec![rail.track, rail.thumb];
        let mut outputs = outputs(tree, progress);
        outputs.extend(rail.bars);
        outputs.push(rail.thumb);
        tree.set_binding(
            root,
            ViewInput {
                controls: controls.clone(),
                interactive: controls,
                outputs,
                focus: None,
                interval: None,
                drag_surface: Some(rail.track),
                swipe_surface: None,
                observe_children: root,
                projected_width: None,
                projected_children: vec![],
                handle: input,
            },
        );
        tree.declare_ids::<crate::components::view_input::ViewInput>(root);
        tree.set_binding(
            root,
            Parts {
                progress,
                slider,
                rail,
                model: self.model.clone(),
            },
        );
        tree.declare_ids::<Parts>(root);
        Ok(root)
    }
}

fn input(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    let Some(parts) = tree.binding::<Parts>(root).cloned() else {
        return false;
    };
    if matches!(event, ViewEvent::Tick) {
        return composed::tick(tree, root, parts.progress);
    }
    let mut model = parts.model.0.borrow_mut();
    let before = model.value();
    if !parts.rail.handle(tree, root, event, &mut model) {
        return false;
    }
    if before != model.value() {
        parts
            .rail
            .sync(tree, parts.slider, &model, model.value().to_string());
        composed::set_controlled_value(tree, root, parts.progress, model.value());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::{view_geometry::ElementAttributes, Direction, NodeKind};

    #[test]
    fn both_controls_use_the_snapped_value_and_live_direction() {
        let mut app = Mikui::new().child(ControlledProgress::new(
            Progress::new("Upload").value(12.).direction(Direction::Rtl),
            Slider::new().min(10.).max(90.).step(5.).value(52.),
        ));
        let tree = app.tree_mut();
        assert!(!tree
            .nodes()
            .any(|n| matches!(n.kind, NodeKind::Custom { .. })));
        let root = tree.get(tree.root()).unwrap().children[0];
        let parts = tree.binding::<Parts>(root).unwrap().clone();
        let assert_value = |tree: &AppTree, value: &str| {
            for id in [parts.progress, parts.rail.thumb] {
                assert!(tree
                    .presentation::<ElementAttributes>(id)
                    .unwrap()
                    .0
                    .contains(&("aria-valuenow", value.into())));
            }
        };
        assert_value(tree, "50");
        assert_eq!(tree.direction(parts.progress), Direction::Rtl);
        assert_eq!(tree.direction(parts.rail.thumb), Direction::Rtl);
        assert!(ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Key(parts.rail.thumb, "ArrowLeft"),
            320.
        ));
        assert_value(tree, "55");
        assert!(ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Drag {
                surface: parts.rail.track,
                width: 300.,
                fraction: 1.,
                start: true
            },
            320.
        ));
        assert_eq!(
            ViewInput::focus_target(tree, parts.rail.track),
            Some(parts.rail.thumb)
        );
        assert_value(tree, "90");
        assert!(ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Key(parts.rail.thumb, "Home"),
            320.
        ));
        assert_value(tree, "10");
    }
}
