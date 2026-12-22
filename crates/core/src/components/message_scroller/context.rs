//! A stepped slider for the amount of the previous turn to leave visible.
use super::controls::{binding, Controller};
use crate::{
    components::view_input::{InlineElement, Passive, ViewEvent, ViewInput},
    headless::{
        slider::Slider,
        traits::{HeadlessComponent, KeyboardInteractable},
    },
};
use mikui_runtime::{
    view_geometry::{ElementAttributes, ViewGeometry},
    AccessRole, AccessSemantics, AppTree, ClassParseError, Direction, NodeId, TextVariant,
};
use mikui_style::slider as style;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, PartialEq)]
pub(super) struct Peek {
    root: NodeId,
    readout: NodeId,
    track: NodeId,
    thumb: NodeId,
    bars: [NodeId; 2],
    label: Rc<str>,
    controller: Controller,
    default: f32,
}

/// The retained model shares its identity across dispatch snapshots.
#[derive(Clone)]
struct Model(Rc<RefCell<Slider>>);

impl PartialEq for Model {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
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
        let (group, readout_slot) = style::inline_widths(min.max(max));
        let root = tree.push_view(actions, group)?;
        tree.set_presentation(root, ViewGeometry::default());
        let slot = tree.push_view(root, readout_slot)?;
        tree.set_presentation(slot, ViewGeometry::default());
        let readout = tree.push_text(slot, "", TextVariant::Body, style::INLINE_VALUE)?;
        tree.set_presentation(readout, InlineElement::Span);
        tree.set_presentation(readout, Passive);
        tree.set_presentation(
            readout,
            ElementAttributes(vec![("aria-hidden", "true".into())]),
        );
        let track = tree.push_view(root, style::INLINE_TRACK)?;
        tree.set_presentation(
            track,
            ViewGeometry {
                fill: true,
                ..Default::default()
            },
        );
        let before = tree.push_view(track, style::BAR)?;
        let thumb = tree.push_view(track, style::INLINE_THUMB)?;
        let after = tree.push_view(track, style::BAR)?;
        for (bar, slot, active) in [
            (before, "slider-range", true),
            (after, "slider-remainder", false),
        ] {
            tree.set_presentation(bar, Passive);
            tree.set_presentation(bar, ElementAttributes(vec![("data-slot", slot.into())]));
            tree.set_presentation(bar, style::inline_bar(active));
        }
        tree.set_presentation(thumb, style::inline_thumb());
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
            track,
            thumb,
            bars: [before, after],
            label: label.into(),
            controller,
            default,
        };
        tree.set_binding(root, Model(Rc::new(RefCell::new(model))));
        tree.set_binding(root, peek.clone());
        let mut input = binding(root, vec![track, thumb], peek.outputs(), handle);
        input.drag_surface = Some(track);
        tree.set_binding(root, input);
        peek.project(tree, false, true);
        Ok(peek)
    }

    pub(super) fn outputs(&self) -> Vec<NodeId> {
        let [before, after] = self.bars;
        vec![
            self.root,
            self.readout,
            self.track,
            self.thumb,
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
        let state = model.state();
        let disabled = state.disabled;
        let value = format!("{}px", state.value);
        tree.set_text(self.readout, &value);
        tree.set_presentation(
            self.root,
            ElementAttributes(vec![
                ("data-slot", "slider".into()),
                ("aria-disabled", disabled.to_string()),
            ]),
        );
        tree.set_presentation(
            self.track,
            ElementAttributes(vec![
                ("data-slot", "slider-track".into()),
                ("tabindex", "-1".into()),
                ("aria-disabled", disabled.to_string()),
            ]),
        );
        tree.set_opacity(
            self.track,
            if disabled {
                style::DISABLED_OPACITY
            } else {
                1.
            },
        );
        tree.set_presentation(
            self.thumb,
            ElementAttributes(vec![
                ("data-slot", "slider-thumb".into()),
                ("role", "slider".into()),
                ("tabindex", if disabled { "-1" } else { "0" }.into()),
                ("aria-disabled", disabled.to_string()),
                ("aria-label", self.label.to_string()),
                ("aria-valuemin", state.min.to_string()),
                ("aria-valuemax", state.max.to_string()),
                ("aria-valuenow", state.value.to_string()),
                ("aria-valuetext", value),
            ]),
        );
        tree.set_presentation(
            self.thumb,
            AccessSemantics {
                role: AccessRole::Slider,
                name: Some(self.label.to_string()),
                disabled,
                focusable: !disabled,
                ..Default::default()
            },
        );
        let fraction = (model.fraction() * f32::from(u16::MAX)).round() as u16;
        for (bar, grow) in self.bars.into_iter().zip([fraction, u16::MAX - fraction]) {
            tree.set_presentation(
                bar,
                ViewGeometry {
                    fill: true,
                    grow: Some(grow),
                    ..Default::default()
                },
            );
        }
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
    match event {
        ViewEvent::Drag {
            surface,
            fraction,
            width,
            ..
        } if surface == peek.track && fraction.is_finite() && width.is_finite() && width > 0. => {
            // The thumb stays within the track even at either endpoint. Hosts
            // already supply fractions measured from logical inline-start.
            let radius = style::inline_thumb().radius;
            let travel = width - 2. * radius;
            model.set_fraction(if travel > 0. {
                (fraction * width - radius) / travel
            } else {
                fraction
            });
            if let Some(mut input) = tree.binding::<ViewInput>(root).cloned() {
                input.focus = Some(peek.thumb);
                tree.set_binding(root, input);
            }
        }
        ViewEvent::Key(
            id,
            key @ ("ArrowRight" | "ArrowLeft" | "ArrowUp" | "ArrowDown" | "Home" | "End" | "PageUp"
            | "PageDown"),
        ) if id == peek.thumb => {
            let key = match (tree.direction(id), key) {
                (Direction::Rtl, "ArrowLeft") => "ArrowRight",
                (Direction::Rtl, "ArrowRight") => "ArrowLeft",
                (_, key) => key,
            };
            model.handle_key_down(key);
        }
        _ => return false,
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
    use mikui_runtime::NodeKind;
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
        ViewInput::dispatch(tree, peek.root, ViewEvent::Key(peek.thumb, name), 320.)
    }

    fn drag(tree: &mut AppTree, peek: &Peek, fraction: f32, start: bool) -> bool {
        ViewInput::dispatch(
            tree,
            peek.root,
            ViewEvent::Drag {
                surface: peek.track,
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
            .presentation::<ElementAttributes>(peek.thumb)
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
        assert_eq!(ViewInput::focus_target(&tree, peek.track), Some(peek.thumb));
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
    fn busy_controls_refuse_input_and_reset_retains_the_same_elements() {
        let (mut tree, peek) = mount(80);
        assert_value(&tree, &peek, 80);
        assert!(key(&mut tree, &peek, "End"));
        assert_value(&tree, &peek, 128);
        let outputs = peek.outputs();
        peek.project(&mut tree, true, false);
        let access = mikui_runtime::tree_access_semantics(&tree, tree.get(peek.thumb).unwrap());
        assert_eq!(access.role, AccessRole::Slider);
        assert_eq!(access.name.as_deref(), Some(LABEL));
        assert!(access.disabled);
        assert!(!access.focusable);
        assert!(!ViewInput::interactive(&tree, peek.track));
        assert!(!ViewInput::interactive(&tree, peek.thumb));
        assert!(!key(&mut tree, &peek, "Home"));
        assert!(!drag(&mut tree, &peek, 0., true));
        assert_value(&tree, &peek, 128);
        peek.project(&mut tree, true, true);
        assert_value(&tree, &peek, 80);
        assert!(!ViewInput::interactive(&tree, peek.thumb));
        peek.project(&mut tree, false, false);
        assert!(ViewInput::interactive(&tree, peek.thumb));
        assert_eq!(peek.outputs(), outputs);
        assert!(outputs.into_iter().all(|id| tree.get(id).is_some()));
        assert!(key(&mut tree, &peek, "ArrowRight"));
        assert_value(&tree, &peek, 81);
    }
}
