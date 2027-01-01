//! Every combination of the Badge, for `measured/`. It is not an example: no
//! viewer list names it.
use mikui_core::components::{Badge, BadgeVariant, ButtonIconPosition, Component, View};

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
const VARIANTS: [(&str, BadgeVariant); 6] = [
    ("default", BadgeVariant::Default),
    ("secondary", BadgeVariant::Secondary),
    ("destructive", BadgeVariant::Destructive),
    ("outline", BadgeVariant::Outline),
    ("ghost", BadgeVariant::Ghost),
    ("link", BadgeVariant::Link),
];
const MARK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor"><path d="M5 12h14"/></svg>"#;

fn badge(variant: BadgeVariant, linked: bool) -> Badge {
    let badge = Badge::new("Badge").variant(variant).nova();
    if linked {
        badge.link("#")
    } else {
        badge
    }
}

fn with_icons(mut badge: Badge, start: bool, end: bool) -> Badge {
    for (asked, position) in [
        (start, ButtonIconPosition::Start),
        (end, ButtonIconPosition::End),
    ] {
        if asked {
            badge = badge.icon(
                position,
                mikui_svg::parse_svg(MARK).expect("valid specimen mark"),
            );
        }
    }
    badge
}

/// A block around its Badge, as the reference's wrapper is. The canvas has flex
/// boxes only.
fn specimen(
    axes: Vec<(&'static str, &'static str)>,
    content: impl Component + 'static,
) -> Specimen {
    let view = View::new();
    #[cfg(feature = "webgpu-canvas")]
    let view = view.class("flex items-start");
    Specimen {
        axes,
        content: view.child(content),
    }
}

/// The same names and order as the reference's page.
fn specimens() -> Vec<Specimen> {
    let mut list = Vec::new();
    for (variant_name, variant) in VARIANTS {
        for (linked_name, linked) in FLAGS {
            for (invalid_name, invalid) in FLAGS {
                list.push(specimen(
                    vec![
                        ("data-specimen-variant", variant_name),
                        ("data-specimen-linked", linked_name),
                        ("data-specimen-invalid", invalid_name),
                    ],
                    badge(variant, linked).invalid(invalid),
                ));
            }
        }
    }
    for (start_name, start) in FLAGS {
        for (end_name, end) in FLAGS {
            list.push(specimen(
                vec![
                    ("data-specimen-start", start_name),
                    ("data-specimen-end", end_name),
                ],
                with_icons(badge(BadgeVariant::Default, false), start, end),
            ));
        }
    }
    for (variant_name, variant) in [VARIANTS[3], VARIANTS[2], VARIANTS[4], VARIANTS[5]] {
        for (linked_name, linked) in FLAGS {
            for (start_name, start) in FLAGS {
                for (end_name, end) in FLAGS {
                    list.push(specimen(
                        vec![
                            ("data-pair-variant", variant_name),
                            ("data-pair-linked", linked_name),
                            ("data-pair-start", start_name),
                            ("data-pair-end", end_name),
                        ],
                        with_icons(badge(variant, linked), start, end),
                    ));
                }
            }
        }
    }
    list
}

/// The canvas cannot be as high as the whole page, so `specimens=` names the
/// first attribute of the family it shows.
#[cfg(feature = "webgpu-canvas")]
fn shown() -> Vec<Specimen> {
    #[cfg(target_arch = "wasm32")]
    let family = super::viewer_button_specimens::query("specimens");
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

/// The name of each Badge shown, in order: the axis values of its specimen.
#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn shown_names() -> Vec<String> {
    shown()
        .iter()
        .map(|specimen| {
            let values: Vec<_> = specimen.axes.iter().map(|axis| axis.1).collect();
            values.join(" ")
        })
        .collect()
}

pub(super) fn examples() -> View {
    // One column, as the Button's specimens are.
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
        let lang = super::viewer_button_specimens::query("lang");
        let ltr = lang.is_none_or(|lang| lang == "en");
        grid = grid.direction(if ltr { Direction::Ltr } else { Direction::Rtl });
    }
    View::new().class("p-6").child(grid)
}

/// Names each specimen's wrapper as the reference does, in the DOM pane.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount() -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::JsValue;
    let missing = || JsValue::from_str("Badge specimen missing");
    let grid = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(missing)?
        .query_selector("[data-slot=badge]")?
        .and_then(|badge| badge.parent_element())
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
    }
    Ok(())
}
