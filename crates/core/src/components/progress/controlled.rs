//! Bind a read-only progress indicator to a single stepped slider.
//! One event updates the slider and its sibling outputs in the same projection.
use super::{composed, outputs, Progress};
use crate::{
    components::{
        slider::parts::{self, Parts as SliderParts},
        view_input::{ViewEvent, ViewInput},
        Component, LowerToTree, LoweringRegistry, Slider,
    },
    headless::progress_name,
};
use mikui_runtime::{AppTree, ClassParseError, NodeId};

use crate::components::View;

/// The slider supplies the initial value and range. The progress builder
/// provides the accessible name, optional label, value format and direction.
pub struct ControlledProgress {
    layout: View,
    slider: Slider,
    origin: crate::origin::Origin,
}

impl ControlledProgress {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(progress: Progress, slider: Slider) -> Self {
        let model = slider.model();
        let name = progress_name(Some(&progress.name)).to_owned();
        let progress = progress.controlled_range(model.values()[0], model.min(), model.max());
        Self {
            origin: crate::origin::Origin::caller(),
            layout: Progress::controlled_layout(progress, slider.root_view()),
            slider: slider.label(name),
        }
    }
}

#[derive(Clone, PartialEq)]
struct Parts {
    progress: NodeId,
    slider: NodeId,
}

impl mikui_runtime::reconcile::RemapIds for Parts {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        Self {
            progress: ids.node(self.progress),
            slider: ids.node(self.slider),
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
        let mounted = self.slider.mount_parts(tree, slider, root)?;
        let Some((config, _)) = parts::current(tree, slider) else {
            return Ok(root);
        };
        if parts::disabled(tree, slider, config) {
            return Ok(root);
        }
        parts::bind_input(tree, slider, input);
        if let Some(mut input) = tree.binding::<ViewInput>(root).cloned() {
            input.outputs = outputs(tree, progress);
            input
                .outputs
                .extend([slider, mounted.control, mounted.track]);
            input.outputs.push(mounted.range);
            input.outputs.extend(&mounted.thumbs);
            input.observe_children = root;
            tree.set_binding(root, input);
        }
        tree.set_binding(root, Parts { progress, slider });
        tree.declare_ids::<Parts>(root);
        Ok(root)
    }
}

/// The value the progress shows: the lowest thumb's.
fn value(tree: &AppTree, slider: NodeId) -> Option<f32> {
    let thumb = *tree.binding::<SliderParts>(slider)?.thumbs.first()?;
    crate::components::slider::read(tree, thumb).map(|slider| slider.values[0])
}

fn input(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    let Some(found) = tree.binding::<Parts>(root).cloned() else {
        return false;
    };
    if matches!(event, ViewEvent::Tick) {
        return composed::tick(tree, root, found.progress);
    }
    let before = value(tree, found.slider);
    if !parts::handle(tree, found.slider, event) {
        return false;
    }
    if let Some(after) = value(tree, found.slider).filter(|&after| Some(after) != before) {
        composed::set_controlled_value(tree, root, found.progress, after);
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
        let slider = tree.binding::<SliderParts>(parts.slider).unwrap().clone();
        let assert_value = |tree: &AppTree, value: &str| {
            for id in [parts.progress, slider.thumbs[0]] {
                assert!(tree
                    .presentation::<ElementAttributes>(id)
                    .unwrap()
                    .0
                    .contains(&("aria-valuenow", value.into())));
            }
        };
        assert_value(tree, "50");
        assert_eq!(tree.direction(parts.progress), Direction::Rtl);
        assert_eq!(tree.direction(slider.thumbs[0]), Direction::Rtl);
        assert!(ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Key(slider.thumbs[0], "ArrowLeft"),
            320.
        ));
        assert_value(tree, "55");
        assert!(ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Drag {
                surface: slider.control,
                width: 300.,
                fraction: 1.,
                start: true
            },
            320.
        ));
        assert_eq!(
            ViewInput::focus_target(tree, slider.control),
            Some(slider.thumbs[0])
        );
        assert_value(tree, "90");
        assert!(ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Key(slider.thumbs[0], "Home"),
            320.
        ));
        assert_value(tree, "10");
    }
}
