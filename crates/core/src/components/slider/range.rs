//! A labelled range: a title, a description and the parts of a two-thumb
//! [`Slider`](super::Slider).
use super::{parts, Orientation};
use crate::components::{view_input::ViewEvent, Component, LowerToTree, LoweringRegistry};
use mikui_runtime::{
    view_geometry::ElementAttributes, AccessRole, AccessSemantics, AppTree, ClassParseError,
    NodeId, TextVariant,
};
use mikui_style::{field::field as field_recipe, slider as style};

type Description = fn([f32; 2]) -> String;

// With the description under the title, the slider stands further off than the
// two stand from each other.
const DESCRIBED_GROUP: &str = "flex flex-col gap-4 w-full max-w-80";
// A description under the title stands closer to it than two parts of a Field do.
const DESCRIBED_TITLE: &str = "flex flex-col gap-1";

pub struct RangeSlider {
    label: String,
    values: [f32; 2],
    min: f32,
    max: f32,
    step: f32,
    large_step: Option<f32>,
    disabled: bool,
    description: Option<Description>,
    output_beside_title: bool,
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
            large_step: None,
            description: None,
            disabled: false,
            output_beside_title: false,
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
    /// As [`Slider::large_step`](super::Slider::large_step).
    pub fn large_step(mut self, amount: f32) -> Self {
        self.large_step = Some(amount);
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
    /// Put the [`description`](Self::description) at the end of the title's
    /// row, as an output of the values.
    pub fn output_beside_title(mut self) -> Self {
        self.output_beside_title = true;
        self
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
        let beside = self.output_beside_title && self.description.is_some();
        let stacked = !beside && self.description.is_some();
        let classes = if stacked {
            DESCRIBED_GROUP
        } else {
            style::GROUP
        };
        let group = tree.push_view(parent, classes)?;
        tree.set_presentation(
            group,
            ElementAttributes(vec![
                ("role", "group".into()),
                ("aria-label", self.label.clone()),
            ]),
        );
        tree.set_presentation(
            group,
            AccessSemantics {
                role: AccessRole::Group,
                name: Some(self.label.clone()),
                ..Default::default()
            },
        );
        let field = field_recipe();
        let row = if beside {
            tree.push_view(group, style::TITLE_ROW)?
        } else if stacked {
            tree.push_view(group, DESCRIBED_TITLE)?
        } else {
            group
        };
        tree.push_text(row, self.label.clone(), TextVariant::Body, style::TITLE)?;
        let output = match self.description {
            Some(format) => {
                let values = parts::Config::from(&*self).model();
                let values = [values.values()[0], values.values()[1]];
                let classes = if beside {
                    style::DESCRIPTION
                } else {
                    field.description
                };
                let text = tree.push_text(row, format(values), TextVariant::Body, classes)?;
                Some(text)
            }
            None => None,
        };
        let root = tree.push_view(group, "slider-root w-full")?;
        let config = parts::Config::from(&*self);
        parts::mount(tree, root, group, output, config)?;
        parts::bind_input(tree, root, input);
        parts::keep_across_runs(tree, root);
        Ok(group)
    }
}

impl From<&RangeSlider> for parts::Config {
    fn from(range: &RangeSlider) -> Self {
        Self {
            min: range.min,
            max: range.max,
            step: range.step,
            large_step: range.large_step,
            values: range.values.to_vec(),
            orientation: Orientation::Horizontal,
            label: range.label.clone(),
            thumb_labels: Vec::new(),
            disabled: range.disabled,
            id: None,
            invalid: false,
            range: true,
            group: false,
            output: range.description,
        }
    }
}

fn input(tree: &mut AppTree, group: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    parts::root_of(tree, group).is_some_and(|root| parts::handle(tree, root, event))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{view_input::ViewInput, Mikui, View};
    use mikui_runtime::{view_geometry::Along, view_geometry::AlongPart, Direction, NodeKind};

    fn mounted(tree: &AppTree, group: NodeId) -> (NodeId, parts::Parts) {
        let root = parts::root_of(tree, group).unwrap();
        (root, tree.binding::<parts::Parts>(root).unwrap().clone())
    }

    fn values(tree: &AppTree, group: NodeId) -> Vec<f32> {
        crate::components::slider::read(tree, parts::root_of(tree, group).unwrap())
            .unwrap()
            .values
    }

    #[test]
    fn labelled_range_updates_text_semantics_and_range() {
        let mut app = Mikui::new()
            .child(RangeSlider::new("Size", [20., 80.]).description(|[a, b]| format!("{a}-{b}")));
        let tree = app.tree_mut();
        let group = tree.get(tree.root()).unwrap().children[0];
        let (_, parts) = mounted(tree, group);
        // A press where the middle of a thumb at 60 would be.
        let thumb = mikui_style::measured::shadcn_nova::slider::THUMB_WIDTH;
        assert!(ViewInput::dispatch(
            tree,
            group,
            ViewEvent::Drag {
                surface: parts.control,
                width: 300. + thumb,
                fraction: (thumb / 2. + 0.6 * 300.) / (300. + thumb),
                start: true
            },
            320.
        ));
        assert_eq!(
            ViewInput::focus_target(tree, parts.control),
            Some(parts.thumbs[1])
        );
        assert!(ViewInput::dispatch(
            tree,
            group,
            ViewEvent::Key(parts.thumbs[0], "ArrowRight"),
            320.
        ));
        assert!(
            matches!(&tree.get(parts.output.unwrap()).unwrap().kind,NodeKind::Text(t) if t.content=="21-60")
        );
        assert!(tree
            .presentation::<ElementAttributes>(parts.thumbs[0])
            .unwrap()
            .0
            .contains(&("aria-valuemax", "60".into())));
        assert_eq!(
            tree.presentation::<Along>(parts.range).unwrap().part,
            AlongPart::Span {
                from: Some(0.21),
                to: 0.6
            }
        );
    }

    #[test]
    fn the_description_stands_under_the_title_or_beside_it() {
        fn range() -> RangeSlider {
            RangeSlider::new("Size", [20., 80.])
        }
        fn described() -> RangeSlider {
            range().description(|[a, b]| format!("{a}-{b}"))
        }
        fn classes(tree: &AppTree, id: NodeId) -> (&str, Vec<NodeId>) {
            let node = tree.get(id).unwrap();
            (node.class.raw(), node.children.clone())
        }
        for (slider, group_classes, row_classes, output_classes) in [
            (
                described(),
                DESCRIBED_GROUP,
                Some(DESCRIBED_TITLE),
                Some(field_recipe().description),
            ),
            (
                described().output_beside_title(),
                style::GROUP,
                Some(style::TITLE_ROW),
                Some(style::DESCRIPTION),
            ),
            (range(), style::GROUP, None, None),
        ] {
            let mut app = Mikui::new().child(slider);
            let tree = app.tree_mut();
            let group = tree.get(tree.root()).unwrap().children[0];
            let (root, parts) = mounted(tree, group);
            let (own, children) = classes(tree, group);
            assert_eq!(own, group_classes);
            assert_eq!(children.len(), 2);
            assert_eq!(children[1], root);
            let Some(row_classes) = row_classes else {
                assert_eq!(classes(tree, children[0]).0, style::TITLE);
                assert_eq!(parts.output, None);
                continue;
            };
            let (row, texts) = classes(tree, children[0]);
            assert_eq!(row, row_classes);
            assert_eq!(classes(tree, texts[0]).0, style::TITLE);
            assert_eq!(parts.output, Some(texts[1]));
            assert_eq!(Some(classes(tree, texts[1]).0), output_classes);
            assert!(ViewInput::dispatch(
                tree,
                group,
                ViewEvent::Key(parts.thumbs[0], "ArrowRight"),
                320.
            ));
            assert!(
                matches!(&tree.get(texts[1]).unwrap().kind, NodeKind::Text(t) if t.content == "21-80")
            );
        }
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
        let group = tree.get(parent).unwrap().children[0];
        let lower = mounted(tree, group).1.thumbs[0];
        for (key, value) in [("ArrowLeft", 21.), ("ArrowRight", 20.), ("ArrowUp", 21.)] {
            assert!(ViewInput::dispatch(
                tree,
                group,
                ViewEvent::Key(lower, key),
                320.
            ));
            assert_eq!(values(tree, group), [value, 80.]);
        }
        tree.set_direction(parent, Some(Direction::Ltr));
        assert!(ViewInput::dispatch(
            tree,
            group,
            ViewEvent::Key(lower, "ArrowLeft"),
            320.
        ));
        assert_eq!(values(tree, group), [20., 80.]);
    }
}
