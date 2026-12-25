//! The seven Base Rhea Drawer examples, shared by DOM and WebGPU.
use super::{viewer_rows::Rows, viewer_toast::notify};
use mikui_core::components::{
    drawer::{Edge, SnapPoint},
    Button, ButtonSize, Drawer, Field, FieldGroup, RadioCards, TextField, TextFieldKind, View,
};
use mikui_core::headless::ButtonVariant;
use std::{cell::Cell, rc::Rc};

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-drawer-rows.json"))
        .sample("demo", demo())
        .sample("sides", sides())
        .sample("swipe-handle", swipe_handle())
        .sample("nested", nested())
        .sample("non-modal", non_modal())
        .sample("snap-points", snap_points())
        .sample("dialog", dialog())
        .finish()
}

fn button(label: &str, variant: ButtonVariant) -> Button {
    Button::new(label)
        .variant(variant)
        .size(ButtonSize::Default)
}

fn demo() -> Drawer {
    let times = [
        ("Standard delivery", "25–35 min · Driver assigned now"),
        ("5:00 PM – 5:15 PM", "Prep starts at 4:45 PM"),
        ("5:30 PM – 5:45 PM", "Good if you're heading home"),
        ("6:00 PM – 6:15 PM", "Most popular · High demand"),
        ("6:30 PM – 6:45 PM", "Last slot before kitchen closes"),
    ];
    let selected = Rc::new(Cell::new(0));
    let choice = selected.clone();
    let options = times
        .iter()
        .enumerate()
        .fold(
            RadioCards::new("Delivery time"),
            |group, (index, (time, detail))| {
                let group = group.option(*time, *detail);
                if index == 0 {
                    group.badge("Fastest")
                } else {
                    group
                }
            },
        )
        .selected(0)
        .on_change(move |index| choice.set(index));
    Drawer::new(
        button("Open Drawer", ButtonVariant::Secondary),
        "Pick a delivery time",
    )
    .description("We'll prepare your order as soon as possible.")
    .wide_side(Edge::Right)
    .mobile_swipe_handle(true)
    .child(options)
    .close(
        button("Confirm Delivery Time", ButtonVariant::Primary).on_press(move || {
            notify(
                &format!("Delivery time confirmed · {}", times[selected.get()].0),
                true,
            );
        }),
    )
    .close(button("Cancel", ButtonVariant::Outline))
}

fn sides() -> Drawer {
    Drawer::new(
        button("Open Left Drawer", ButtonVariant::Secondary),
        "Move Goal",
    )
    .side(Edge::Left)
    .description("Set your daily activity goal.")
    .placeholder()
    .close(button("Close", ButtonVariant::Primary))
}

fn swipe_handle() -> Drawer {
    Drawer::new(button("Open Drawer", ButtonVariant::Secondary), "Drawer")
        .description("Drawer with a swipe handle.")
        .swipe_handle(true)
        .placeholder()
        .close(button("Close", ButtonVariant::Primary))
}

fn nested() -> Drawer {
    let stack = [
        (
            "Open Drawer",
            "Drawer",
            "Open another drawer from the same direction.",
        ),
        (
            "Open Nested Drawer",
            "Nested Drawer",
            "The parent drawer stays mounted behind this one.",
        ),
        (
            "Open Third Drawer",
            "Third Drawer",
            "Two drawers are stacked behind this one.",
        ),
        (
            "Open Fourth Drawer",
            "Fourth Drawer",
            "This is the frontmost drawer in the stack.",
        ),
    ];
    stack
        .into_iter()
        .enumerate()
        .rev()
        .fold(None, |child, (i, (label, title, description))| {
            let variant = if i == 0 {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Outline
            };
            let mut panel = Drawer::new(button(label, variant), title)
                .description(description)
                .wide_side(Edge::Right)
                .mobile_swipe_handle(true)
                .placeholder_ratio(16, 9);
            if let Some(inner) = child {
                panel = panel.footer(inner);
            }
            Some(panel.close(button("Close", ButtonVariant::Outline)))
        })
        .unwrap()
}

fn non_modal() -> Drawer {
    Drawer::new(
        button("Non Modal", ButtonVariant::Outline),
        "Non Modal Drawer",
    )
    .modal(false)
    .dismiss_outside(false)
    .side(Edge::Right)
    .placeholder()
    .close(button("Close", ButtonVariant::Primary))
}

fn snap_points() -> Drawer {
    Drawer::new(
        button("Open Snap Drawer", ButtonVariant::Outline),
        "Snap points",
    )
    .description("Drag the drawer to snap between a compact peek and a near full-height view.")
    .snap_points([SnapPoint::Pixels(31. * 16.), SnapPoint::Fraction(1.)])
    .swipe_handle(true)
    .placeholder()
    .close(button("Close", ButtonVariant::Primary))
}

fn dialog() -> Drawer {
    Drawer::new(
        button("Edit Profile", ButtonVariant::Outline),
        "Edit profile",
    )
    .description("Make changes to your profile here. Click save when you're done.")
    .wide_side(Edge::Center)
    .child(
        FieldGroup::new()
            .child(Field::new(
                "Email",
                TextField::new("shadcn@example.com").kind(TextFieldKind::Email),
            ))
            .child(Field::new("Username", TextField::new("@shadcn"))),
    )
    .close(button("Save changes", ButtonVariant::Primary))
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn inspect(canvas: &mikui_web::canvas::CanvasHandle) -> String {
    use mikui_core::components::overlay::{self, Bounds};
    use mikui_core::components::view_input::ViewInput;
    use mikui_runtime::{view_geometry::ElementAttributes, NodeKind};
    use serde_json::json;

    let [x, y, width, height] = canvas.debug_overlay_viewport();
    canvas.inspect(|tree, layouts| {
        let viewport = Bounds {
            x,
            y,
            width,
            height,
        };
        let layers = overlay::layers(tree, viewport);
        let controls = layouts
            .iter()
            .filter_map(|layout| {
                let node = tree.get(layout.node)?;
                let name = match &node.kind {
                    NodeKind::Button(props) => &props.label,
                    NodeKind::TextField(props) => &props.value,
                    NodeKind::View(_) if ViewInput::interactive(tree, node.id) => {
                        let attributes = tree.presentation::<ElementAttributes>(node.id)?;
                        &attributes.0.iter().find(|(key, _)| *key == "aria-label")?.1
                    }
                    _ => return None,
                };
                let rect = layout.rect;
                let layer = layers
                    .iter()
                    .rposition(|l| overlay::contains(tree, l.panel, node.id));
                let selected = ViewInput::focus_target(tree, node.id) == Some(node.id);
                Some(json!({
                    "name": name, "selected": selected, "layer": layer,
                    "x": rect.origin.x + rect.size.width / 2.,
                    "y": rect.origin.y + rect.size.height / 2.,
                    "height": rect.size.height,
                }))
            })
            .collect::<Vec<_>>();
        let surfaces = layers.iter().map(|layer| {
            let r = layer.rect;
            json!({"x": r.x, "y": r.y, "width": r.width, "height": r.height, "modal": layer.modal})
        }).collect::<Vec<_>>();
        // The top panel's parts, by their slot.
        let parts = layers.last().map(|layer| {
            layouts
                .iter()
                .filter(|layout| overlay::contains(tree, layer.panel, layout.node))
                .filter_map(|layout| {
                    let attributes = tree.presentation::<ElementAttributes>(layout.node);
                    let slot = attributes.and_then(|attributes| {
                        attributes.0.iter().find(|(key, _)| *key == "data-slot")
                    });
                    // The handle's bar is the handle row's child.
                    let parent = tree.get(layout.node)?.parent?;
                    let bar = tree
                        .presentation::<ElementAttributes>(parent)
                        .is_some_and(|a| a.0.iter().any(|(_, value)| value == "drawer-handle"));
                    let slot = match slot {
                        Some((_, slot)) => slot.as_str(),
                        None if bar => "drawer-handle-bar",
                        None => return None,
                    };
                    let r = layout.rect;
                    let painted: serde_json::Value =
                        serde_json::from_str(&canvas.debug_painted(layout.node)).ok()?;
                    Some(json!({"slot": slot, "node": layout.node.index(),
                        "rect": [r.origin.x, r.origin.y, r.size.width, r.size.height],
                        "lines": painted["lines"], "radius": painted["radius"]}))
                })
                .collect::<Vec<_>>()
        });
        json!({"controls": controls, "layers": surfaces, "parts": parts}).to_string()
    })
}

#[cfg(test)]
mod tests {
    use mikui_core::components::{overlay, Mikui};

    #[test]
    fn seven_examples_include_three_additional_nested_layers() {
        let app = Mikui::new().child(super::examples());
        let tree = app.tree();
        let roots = tree
            .nodes()
            .filter_map(|n| overlay::parts(tree, n.id))
            .collect::<Vec<_>>();
        assert_eq!(roots.len(), 10);
        for (trigger, panel) in roots {
            assert!(overlay::is_trigger(tree, trigger));
            assert!(tree.get(panel).unwrap().resolved.hidden);
        }
    }
}
