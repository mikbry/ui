//! A stepped slider for the amount of the previous turn to leave visible.
use super::controls::{binding, Controller};
use crate::{
    components::slider::rail::{Model, Rail},
    components::view_input::{InlineElement, Passive, ViewEvent, ViewInput},
    headless::slider::Slider,
};
use mikui_runtime::{
    view_geometry::{ElementAttributes, ViewGeometry},
    AppTree, ClassParseError, NodeId, TextVariant,
};
use mikui_style::slider as style;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, PartialEq)]
pub(super) struct Peek {
    root: NodeId,
    readout: NodeId,
    rail: Rail,
    controller: Controller,
    default: f32,
}

impl Peek {
    pub(super) fn lower(
        tree: &mut AppTree,
        actions: NodeId,
        controller: Controller,
        label: String,
        min: u32,
        max: u32,
        default: u32,
    ) -> Result<Self, ClassParseError> {
        let recipe = style::inline_slider(min.max(max));
        let root = tree.push_view(actions, recipe.group)?;
        tree.set_presentation(root, ViewGeometry::default());
        let slot = tree.push_view(root, recipe.readout)?;
        tree.set_presentation(slot, ViewGeometry::default());
        let readout = tree.push_text(slot, "", TextVariant::Body, style::INLINE_VALUE)?;
        tree.set_presentation(readout, InlineElement::Span);
        tree.set_presentation(readout, Passive);
        tree.set_presentation(
            readout,
            ElementAttributes(vec![("aria-hidden", "true".into())]),
        );
        let rail = Rail::lower(tree, root, label, style::inline_rail(&recipe))?;
        let model = Slider::builder()
            .min(min as f32)
            .max(max as f32)
            .step(1.)
            .value(default as f32)
            .build();
        let default = model.value();
        let peek = Self {
            root,
            readout,
            rail,
            controller,
            default,
        };
        tree.set_binding(root, Model(Rc::new(RefCell::new(model))));
        tree.set_binding(root, peek.clone());
        let mut input = binding(
            root,
            vec![peek.rail.track, peek.rail.thumb],
            peek.outputs(),
            handle,
        );
        input.drag_surface = Some(peek.rail.track);
        tree.set_binding(root, input);
        tree.declare_ids::<ViewInput>(root);
        peek.project(tree, false, true);
        Ok(peek)
    }

    pub(super) fn outputs(&self) -> Vec<NodeId> {
        let [before, after] = self.rail.bars;
        vec![
            self.root,
            self.readout,
            self.rail.track,
            self.rail.thumb,
            before,
            after,
        ]
    }

    pub(super) fn project(&self, tree: &mut AppTree, disabled: bool, reset: bool) {
        let Some(model) = tree.binding::<Model>(self.root).cloned() else {
            return;
        };
        let disabled = disabled || tree.inherits_disabled(self.root);
        let mut model = model.0.borrow_mut();
        if !reset && model.is_disabled() == disabled {
            return;
        }
        if reset {
            // A disabled slider can still receive a programmatic reset.
            model.set_disabled(false);
            model.set_value(self.default);
            self.controller
                .model
                .borrow_mut()
                .set_previous_item_peek(model.value());
        }
        model.set_disabled(disabled);
        self.sync(tree, &model);
    }

    fn sync(&self, tree: &mut AppTree, model: &Slider) {
        let disabled = model.is_disabled();
        let value = format!("{}px", model.value());
        tree.set_text(self.readout, &value);
        self.rail.sync(tree, self.root, model, value);
        if let Some(mut input) = tree.binding::<ViewInput>(self.root).cloned() {
            input.interactive = if disabled {
                vec![]
            } else {
                input.controls.clone()
            };
            if disabled {
                input.focus = None;
            }
            tree.set_binding(self.root, input);
        }
    }
}

fn handle(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    let (Some(peek), Some(model)) = (
        tree.binding::<Peek>(root).cloned(),
        tree.binding::<Model>(root).cloned(),
    ) else {
        return false;
    };
    let mut model = model.0.borrow_mut();
    let before = model.value();
    if !peek.rail.handle(tree, root, event, &mut model) {
        return false;
    }
    if model.value() != before {
        peek.controller
            .model
            .borrow_mut()
            .set_previous_item_peek(model.value());
        peek.sync(tree, &model);
        drop(model);
        peek.controller.wake.request();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        components::scroll_projection::ScrollWake, headless::message_scroller::MessageScroller,
    };
    use mikui_runtime::{AccessRole, Direction, NodeKind};
    use std::cell::Cell;

    const LABEL: &str = "Previous context peek";

    fn mount(default: u32) -> (AppTree, Peek) {
        let mut tree = AppTree::new();
        let actions = tree.root();
        let controller = Controller {
            model: Rc::new(RefCell::new(MessageScroller::default())),
            wake: ScrollWake::default(),
        };
        let peek = Peek::lower(
            &mut tree,
            actions,
            controller,
            LABEL.into(),
            64,
            128,
            default,
        )
        .unwrap();
        (tree, peek)
    }

    fn key(tree: &mut AppTree, peek: &Peek, name: &str) -> bool {
        ViewInput::dispatch(tree, peek.root, ViewEvent::Key(peek.rail.thumb, name), 320.)
    }

    fn drag(tree: &mut AppTree, peek: &Peek, fraction: f32, start: bool) -> bool {
        ViewInput::dispatch(
            tree,
            peek.root,
            ViewEvent::Drag {
                surface: peek.rail.track,
                fraction,
                width: 80.,
                start,
            },
            320.,
        )
    }

    fn assert_value(tree: &AppTree, peek: &Peek, value: u32) {
        let mut expected = MessageScroller::default();
        expected.set_previous_item_peek(value as f32);
        assert_eq!(*peek.controller.model.borrow(), expected);
        let readout = format!("{value}px");
        assert!(matches!(
            &tree.get(peek.readout).unwrap().kind,
            NodeKind::Text(text) if text.content == readout
        ));
        let attributes = &tree
            .presentation::<ElementAttributes>(peek.rail.thumb)
            .unwrap()
            .0;
        for pair in [
            ("aria-label", LABEL.into()),
            ("aria-valuemin", "64".into()),
            ("aria-valuemax", "128".into()),
            ("aria-valuenow", value.to_string()),
            ("aria-valuetext", readout),
        ] {
            assert!(attributes.contains(&pair));
        }
        let [before, after] = peek
            .rail
            .bars
            .map(|id| tree.presentation::<ViewGeometry>(id).unwrap().grow.unwrap());
        assert_eq!(before + after, u16::MAX);
    }

    #[test]
    fn edits_the_scroller_from_logical_pointer_and_keyboard_positions() {
        let (mut tree, peek) = mount(64);
        let wakes = Rc::new(Cell::new(0));
        let count = wakes.clone();
        let callback: Rc<dyn Fn()> = Rc::new(move || count.set(count.get() + 1));
        peek.controller.wake.subscribe(&callback);
        assert_value(&tree, &peek, 64);
        assert!(key(&mut tree, &peek, "Home"));
        assert_eq!(wakes.get(), 0);
        assert!(!key(&mut tree, &peek, "Tab"));
        assert!(drag(&mut tree, &peek, (8. + 0.75 * 64.) / 80., true));
        assert_value(&tree, &peek, 112);
        assert_eq!(
            ViewInput::focus_target(&tree, peek.rail.track),
            Some(peek.rail.thumb)
        );
        assert!(drag(&mut tree, &peek, 1., false));
        assert_value(&tree, &peek, 128);
        assert!(key(&mut tree, &peek, "PageDown"));
        assert_value(&tree, &peek, 118);
        tree.set_direction(peek.root, Some(Direction::Rtl));
        assert!(key(&mut tree, &peek, "ArrowLeft"));
        assert_value(&tree, &peek, 119);
        assert!(key(&mut tree, &peek, "ArrowUp"));
        assert_value(&tree, &peek, 120);
        assert_eq!(wakes.get(), 5);
    }

    #[test]
    fn a_drag_past_the_rails_ends_stops_at_them() {
        let (mut tree, peek) = mount(80);
        // A host sends the fraction as the pointer has it.
        for (fraction, value) in [(-0.5, 64), (1.5, 128), (-3., 64)] {
            assert!(drag(&mut tree, &peek, fraction, false));
            assert_value(&tree, &peek, value);
        }
    }

    #[test]
    fn busy_controls_refuse_input_and_reset_retains_the_same_elements() {
        let (mut tree, peek) = mount(80);
        assert_value(&tree, &peek, 80);
        assert!(key(&mut tree, &peek, "End"));
        assert_value(&tree, &peek, 128);
        let outputs = peek.outputs();
        peek.project(&mut tree, true, false);
        let access =
            mikui_runtime::tree_access_semantics(&tree, tree.get(peek.rail.thumb).unwrap());
        assert_eq!(access.role, AccessRole::Slider);
        assert_eq!(access.name.as_deref(), Some(LABEL));
        assert!(access.disabled);
        assert!(!access.focusable);
        assert!(!ViewInput::interactive(&tree, peek.rail.track));
        assert!(!ViewInput::interactive(&tree, peek.rail.thumb));
        assert!(!key(&mut tree, &peek, "Home"));
        assert!(!drag(&mut tree, &peek, 0., true));
        assert_value(&tree, &peek, 128);
        peek.project(&mut tree, true, true);
        assert_value(&tree, &peek, 80);
        assert!(!ViewInput::interactive(&tree, peek.rail.thumb));
        peek.project(&mut tree, false, false);
        assert!(ViewInput::interactive(&tree, peek.rail.thumb));
        assert_eq!(peek.outputs(), outputs);
        assert!(outputs.into_iter().all(|id| tree.get(id).is_some()));
        assert!(key(&mut tree, &peek, "ArrowRight"));
        assert_value(&tree, &peek, 81);
    }
}
