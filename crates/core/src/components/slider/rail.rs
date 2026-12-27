//! A shared track, two fill segments and a single slider thumb.
//! The containing composition chooses the model and the dependent outputs.
use crate::{
    components::view_input::{Passive, ViewEvent, ViewInput},
    headless::{slider::Slider, traits::HeadlessComponent},
};
use mikui_runtime::{
    view_geometry::{ElementAttributes, ViewGeometry},
    AppTree, ClassParseError, Direction, NodeId,
};
use mikui_style::slider as style;
use std::{cell::RefCell, rc::Rc};

/// The retained model shares its identity across dispatch snapshots.
#[derive(Clone)]
pub(crate) struct Model(pub Rc<RefCell<Slider>>);

impl PartialEq for Model {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct Rail {
    pub track: NodeId,
    pub thumb: NodeId,
    pub bars: [NodeId; 2],
    label: Rc<str>,
    inset: f32,
}

impl mikui_runtime::reconcile::RemapIds for Rail {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        Self {
            track: ids.node(self.track),
            thumb: ids.node(self.thumb),
            bars: self.bars.map(|id| ids.node(id)),
            ..self.clone()
        }
    }
}

impl Rail {
    pub fn lower(
        tree: &mut AppTree,
        root: NodeId,
        label: String,
        recipe: style::Rail,
    ) -> Result<Self, ClassParseError> {
        let track = tree.push_view(root, recipe.track)?;
        tree.set_presentation(
            track,
            ViewGeometry {
                fill: recipe.fill,
                ..Default::default()
            },
        );
        let before = tree.push_view(track, style::BAR)?;
        let thumb = tree.push_view(track, recipe.thumb)?;
        let after = tree.push_view(track, style::BAR)?;
        for (bar, slot, active) in [
            (before, "slider-range", true),
            (after, "slider-remainder", false),
        ] {
            tree.set_presentation(bar, Passive);
            tree.set_presentation(bar, ElementAttributes(vec![("data-slot", slot.into())]));
            tree.set_presentation(bar, (recipe.bar)(active));
        }
        tree.set_presentation(thumb, recipe.surface);
        if let Some(ring) = recipe.hover_ring {
            tree.set_presentation(thumb, mikui_style::element::HoverRing(ring));
        }

        Ok(Self {
            track,
            thumb,
            bars: [before, after],
            label: label.into(),
            inset: recipe.surface.radius,
        })
    }

    pub fn sync(&self, tree: &mut AppTree, root: NodeId, model: &Slider, value: String) {
        let state = model.state();
        let disabled = state.disabled;
        tree.set_presentation(
            root,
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
        tree.declare_opacity(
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
        tree.set_presentation(self.thumb, model.semantics(&self.label));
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
    }

    pub fn handle(
        &self,
        tree: &mut AppTree,
        root: NodeId,
        event: ViewEvent<'_>,
        model: &mut Slider,
    ) -> bool {
        match event {
            ViewEvent::Drag {
                surface,
                fraction,
                width,
                ..
            } if surface == self.track && model.track_position(fraction, width, self.inset) => {
                if let Some(mut input) = tree.binding::<ViewInput>(root).cloned() {
                    input.focus = Some(self.thumb);
                    tree.set_binding(root, input);
                }
            }
            ViewEvent::Key(id, key) if id == self.thumb => {
                return model.inline_key(key, tree.direction(id) == Direction::Rtl);
            }
            _ => return false,
        }

        true
    }
}
