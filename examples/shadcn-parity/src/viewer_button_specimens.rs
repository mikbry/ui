//! Every combination of the Button and of a link drawn as one, for `measured/`.
//! It is not an example: no viewer list names it.
use mikui_core::components::element_command::ButtonState;
use mikui_core::components::field::FieldWidth;
use mikui_core::components::{
    Button, ButtonGroup, ButtonGroupOrientation, ButtonIconPosition, ButtonSize, Component, Field,
    FieldGroup, InputGroup, InputGroupAlign, LowerToTree, LoweringRegistry, TextField, View,
};
use mikui_core::headless::ButtonVariant;
use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::{AppTree, ClassParseError, NodeId};

/// A Button with a popup, open or closed. `Button` has no method for either, so
/// both go into the tree, where each renderer reads them.
pub(super) struct Marked {
    button: Button,
    popup: bool,
    expanded: bool,
}

impl Component for Marked {}

impl LowerToTree for Marked {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let id = self.button.lower_to_tree(tree, parent, registry)?;
        let mut attributes = tree
            .presentation::<ElementAttributes>(id)
            .map_or_else(Vec::new, |own| own.0.clone());
        if self.popup {
            attributes.push(("aria-haspopup", "menu".into()));
        }
        // A link takes the attribute from here only.
        attributes.push(("aria-expanded", self.expanded.to_string()));
        tree.set_presentation(id, ElementAttributes(attributes));
        // The canvas reads the open state from here.
        tree.set_presentation(
            id,
            ButtonState {
                controls: id,
                expanded: Some(self.expanded),
                pressed: None,
            },
        );
        tree.declare_ids::<ButtonState>(id);
        Ok(id)
    }
}

/// The data attributes of a specimen's wrapper and its content.
// Only the DOM pane names the wrappers.
#[cfg_attr(
    not(all(target_arch = "wasm32", not(feature = "webgpu-canvas"))),
    allow(dead_code)
)]
struct Specimen {
    axes: Vec<(&'static str, &'static str)>,
    content: View,
}

const FLAGS: [(&str, bool); 2] = [("false", false), ("true", true)];
const VARIANTS: [(&str, ButtonVariant); 6] = [
    ("default", ButtonVariant::Primary),
    ("outline", ButtonVariant::Outline),
    ("secondary", ButtonVariant::Secondary),
    ("ghost", ButtonVariant::Ghost),
    ("destructive", ButtonVariant::Destructive),
    ("link", ButtonVariant::Link),
];
const SIZES: [(&str, ButtonSize); 8] = [
    ("default", ButtonSize::Default),
    ("xs", ButtonSize::Xs),
    ("sm", ButtonSize::Sm),
    ("lg", ButtonSize::Lg),
    ("icon", ButtonSize::Icon),
    ("icon-xs", ButtonSize::IconXs),
    ("icon-sm", ButtonSize::IconSm),
    ("icon-lg", ButtonSize::IconLg),
];
const ICONS: [&str; 3] = ["none", "start", "end"];
const MARK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor"><path d="M5 12h14"/></svg>"#;

// A handler, so that the Button takes the keyboard focus.
fn button(variant: ButtonVariant, size: ButtonSize) -> Button {
    Button::new("Button")
        .variant(variant)
        .size(size)
        .on_press(|| {})
}

/// An icon size has the mark alone. A text size has it beside the label, after
/// it where no icon is asked for.
fn marked_button(variant: ButtonVariant, size: (&str, ButtonSize), icon: &str) -> Button {
    let icon_only = size.0.starts_with("icon");
    let position = match icon {
        "start" => ButtonIconPosition::Start,
        "none" if icon_only => ButtonIconPosition::Start,
        _ => ButtonIconPosition::End,
    };
    let button = Button::new(if icon_only { "" } else { "Button" })
        .variant(variant)
        .size(size.1)
        .on_press(|| {})
        .icon(
            position,
            mikui_svg::parse_svg(MARK).expect("valid specimen mark"),
        );
    if icon == "none" {
        button.keep_text_padding()
    } else {
        button
    }
}

/// A block around its control, as the reference's wrapper is. The canvas has
/// flex boxes only.
fn wrapper(content: impl Component + 'static) -> View {
    let view = View::new();
    #[cfg(feature = "webgpu-canvas")]
    let view = view.class("flex items-start");
    view.child(content)
}

fn specimen(
    axes: Vec<(&'static str, &'static str)>,
    content: impl Component + 'static,
) -> Specimen {
    Specimen {
        axes,
        content: wrapper(content),
    }
}

/// The same names and order as the reference's page.
fn specimens() -> Vec<Specimen> {
    let mut list = Vec::new();
    for (variant_name, variant) in VARIANTS {
        for (disabled_name, disabled) in FLAGS {
            for (invalid_name, invalid) in FLAGS {
                for (popup_name, popup) in FLAGS {
                    for (expanded_name, expanded) in FLAGS {
                        let button = button(variant, ButtonSize::Default)
                            .disabled(disabled)
                            .invalid(invalid);
                        list.push(specimen(
                            vec![
                                ("data-specimen-variant", variant_name),
                                ("data-specimen-disabled", disabled_name),
                                ("data-specimen-invalid", invalid_name),
                                ("data-specimen-popup", popup_name),
                                ("data-specimen-expanded", expanded_name),
                            ],
                            Marked {
                                button,
                                popup,
                                expanded,
                            },
                        ));
                    }
                }
            }
        }
    }
    for size in SIZES {
        for icon in ICONS {
            for (group_name, group) in FLAGS {
                let button = marked_button(ButtonVariant::Primary, size, icon);
                let axes = vec![
                    ("data-specimen-size", size.0),
                    ("data-specimen-icon", icon),
                    ("data-specimen-group", group_name),
                ];
                list.push(if group {
                    specimen(axes, ButtonGroup::new().child(button))
                } else {
                    specimen(axes, button)
                });
            }
        }
    }
    // The group's own places. They are here so that what follows stands where
    // the reference has it.
    for position in ["first", "middle", "last", "only"] {
        for (orientation_name, orientation) in [
            ("horizontal", ButtonGroupOrientation::Horizontal),
            ("vertical", ButtonGroupOrientation::Vertical),
        ] {
            let outline = || button(ButtonVariant::Outline, ButtonSize::Default);
            let mut group = ButtonGroup::new().orientation(orientation);
            if matches!(position, "middle" | "last") {
                group = group.child(outline());
            }
            group = group.child(outline());
            if matches!(position, "first" | "middle") {
                group = group.child(outline());
            }
            list.push(specimen(
                vec![
                    ("data-specimen-position", position),
                    ("data-specimen-orientation", orientation_name),
                ],
                group,
            ));
        }
    }
    for (variant_name, variant) in [VARIANTS[1], VARIANTS[4], VARIANTS[5]] {
        for size in [SIZES[1], SIZES[3], SIZES[6]] {
            list.push(specimen(
                vec![
                    ("data-pair-variant", variant_name),
                    ("data-pair-size", size.0),
                ],
                marked_button(variant, size, "none"),
            ));
        }
    }
    for (variant_name, variant) in VARIANTS {
        for (invalid_name, invalid) in FLAGS {
            for (popup_name, popup) in FLAGS {
                for (expanded_name, expanded) in FLAGS {
                    let button = button(variant, ButtonSize::Default)
                        .link("#")
                        .invalid(invalid);
                    list.push(specimen(
                        vec![
                            ("data-link-variant", variant_name),
                            ("data-link-invalid", invalid_name),
                            ("data-link-popup", popup_name),
                            ("data-link-expanded", expanded_name),
                        ],
                        Marked {
                            button,
                            popup,
                            expanded,
                        },
                    ));
                }
            }
        }
    }
    for size in SIZES {
        for icon in ICONS {
            list.push(specimen(
                vec![("data-link-size", size.0), ("data-link-icon", icon)],
                marked_button(ButtonVariant::Primary, size, icon).link("#"),
            ));
        }
    }
    for mix in MIXES {
        for (variant_name, variant) in [VARIANTS[0], VARIANTS[1]] {
            list.push(mixed(mix, variant_name, variant));
        }
    }
    // A valid Input Group action, for its motion.
    for (variant_name, variant) in [VARIANTS[3], VARIANTS[1], VARIANTS[0]] {
        let group = InputGroup::new(TextField::new("").accessible_name("Value"))
            .nova()
            .action(InputGroupAlign::InlineEnd, button(variant, ButtonSize::Xs));
        list.push(Specimen {
            axes: vec![("data-action-variant", variant_name)],
            content: wrapper(FieldGroup::new().width(FieldWidth::Xs).content(group)),
        });
    }
    list
}

const MIXES: [&str; 5] = [
    "field-invalid",
    "field-disabled",
    "group-invalid",
    "input-action-invalid",
    "input-group-invalid",
];

/// A Button inside a Field, a Button Group or an Input Group, all of one width.
fn mixed(mix: &'static str, variant_name: &'static str, variant: ButtonVariant) -> Specimen {
    let plain = || button(variant, ButtonSize::Default);
    let field = || {
        Field::new(
            "Label",
            ButtonGroup::new()
                .input(TextField::new("").accessible_name("Value"))
                .child(plain()),
        )
    };
    let action = |invalid| {
        InputGroup::new(
            TextField::new("")
                .accessible_name("Value")
                .invalid(!invalid),
        )
        .nova()
        .action(
            InputGroupAlign::InlineEnd,
            button(variant, ButtonSize::Xs).invalid(invalid),
        )
    };
    let column = FieldGroup::new().width(FieldWidth::Xs);
    Specimen {
        axes: vec![("data-mix", mix), ("data-mix-variant", variant_name)],
        content: wrapper(match mix {
            "field-invalid" => column.content(field().invalid(true)),
            "field-disabled" => column.content(field().disabled(true)),
            "group-invalid" => column.content(
                ButtonGroup::new()
                    .child(plain())
                    .child(plain().invalid(true))
                    .child(plain()),
            ),
            "input-action-invalid" => column.content(action(true)),
            _ => column.content(action(false)),
        }),
    }
}

/// One value of the address's query.
#[cfg(target_arch = "wasm32")]
pub(super) fn query(name: &str) -> Option<String> {
    let query = web_sys::window()?.location().search().ok()?;
    query
        .trim_start_matches('?')
        .split('&')
        .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
        .map(str::to_owned)
}

/// The canvas cannot be as high as the whole page, so `specimens=` names the
/// first attribute of the family it shows.
#[cfg(feature = "webgpu-canvas")]
fn shown() -> Vec<Specimen> {
    #[cfg(target_arch = "wasm32")]
    let family = query("specimens");
    #[cfg(not(target_arch = "wasm32"))]
    let family = None::<String>;
    let mut list = specimens();
    list.retain(|specimen| {
        family
            .as_deref()
            .is_none_or(|name| specimen.axes[0].0 == name)
    });
    list
}

/// The name of each Button shown, in order: the axis values of its specimen.
/// A group's specimen measures one of its Buttons, and the others are numbered.
#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn shown_names() -> Vec<String> {
    shown()
        .iter()
        .flat_map(|specimen| {
            let values: Vec<_> = specimen.axes.iter().map(|axis| axis.1).collect();
            let name = values.join(" ");
            let (count, measured) = match specimen.axes[0] {
                ("data-specimen-position", "only") => (1, 0),
                ("data-specimen-position", "first") => (2, 0),
                ("data-specimen-position", "last") => (2, 1),
                ("data-specimen-position", _) => (3, 1),
                ("data-mix", "group-invalid") => (3, 1),
                _ => (1, 0),
            };
            (0..count).map(move |at| {
                if at == measured {
                    name.clone()
                } else {
                    format!("{name} beside {at}")
                }
            })
        })
        .collect()
}

pub(super) fn examples() -> View {
    // One column, 24 px in from each side, which is how the reference's page
    // lays out: its stylesheet has none of its own page's column classes.
    let mut grid = View::new().class("flex flex-col gap-8");
    #[cfg(feature = "webgpu-canvas")]
    let list = shown();
    #[cfg(not(feature = "webgpu-canvas"))]
    let list = specimens();
    for specimen in list {
        grid = grid.child(specimen.content);
    }
    #[cfg(target_arch = "wasm32")]
    {
        use mikui_core::layout::Direction;
        let lang = query("lang");
        let ltr = lang.is_none_or(|lang| lang == "en");
        grid = grid.direction(if ltr { Direction::Ltr } else { Direction::Rtl });
    }
    View::new().class("p-6").child(grid)
}

/// Names each specimen's wrapper as the reference does, in the DOM pane.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount() -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::JsValue;
    let missing = || JsValue::from_str("Button specimen missing");
    let grid = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(missing)?
        .query_selector(".btn")?
        .and_then(|button| button.parent_element())
        .and_then(|wrapper| wrapper.parent_element())
        .ok_or_else(missing)?;
    let wrappers = grid.children();
    let specimens = specimens();
    if wrappers.length() as usize != specimens.len() {
        return Err(missing());
    }
    for (index, specimen) in specimens.iter().enumerate() {
        let wrapper = wrappers.item(index as u32).ok_or_else(missing)?;
        for (name, value) in &specimen.axes {
            wrapper.set_attribute(name, value)?;
        }
        // In a group's specimen, the Button that stands in the named place.
        if let ("data-specimen-position", position) = specimen.axes[0] {
            let place = u32::from(matches!(position, "middle" | "last"));
            wrapper
                .first_element_child()
                .and_then(|group| group.children().item(place))
                .ok_or_else(missing)?
                .set_attribute("data-measured", "")?;
        }
    }
    Ok(())
}
