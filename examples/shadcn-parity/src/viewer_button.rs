//! The shared Mik/ui recipe for the Base UI Button page.

use mikui_core::components::{Button, ButtonGroup, ButtonIconPosition, ButtonSize, View};
use mikui_core::headless::ButtonVariant;

use ButtonIconPosition::{End, Start};
use ButtonSize::{Default, Icon, IconLg, IconSm, IconXs, Lg, Sm, Xs};
use ButtonVariant::{Destructive, Ghost, Link, Outline, Primary, Secondary};

// Lucide (ISC, https://github.com/lucide-icons/lucide) supplies the arrow,
// circle-fading-arrow-up and plus glyphs. The branch and fork glyphs come
// from Tabler Icons (MIT, https://github.com/tabler/tabler-icons).
const ARROW_UP: &str = r#"<path d="m5 12 7-7 7 7M12 19V5"/>"#;
const ARROW_UP_RIGHT: &str = r#"<path d="M7 7h10v10M7 17 17 7"/>"#;
const UPLOAD: &str = r#"<path d="M12 2a10 10 0 0 1 7.38 16.75m-3.38-6.75-4-4-4 4M12 16V8M2.5 8.875a10 10 0 0 0-.5 3M2.83 16a10 10 0 0 0 2.43 3.4M4.636 5.235a10 10 0 0 1 .891-.857M8.644 21.42a10 10 0 0 0 7.631-.38"/>"#;
pub(super) const ARROW_LEFT: &str = r#"<path d="m12 19-7-7 7-7M19 12H5"/>"#;
pub(super) const PLUS: &str = r#"<path d="M5 12h14M12 5v14"/>"#;
const MORE_OPTIONS: &str = r#"<circle cx="5" cy="12" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/>"#;
const GIT_BRANCH: &str = r#"<path d="M5 18a2 2 0 1 0 4 0a2 2 0 1 0-4 0M5 6a2 2 0 1 0 4 0a2 2 0 1 0-4 0M15 6a2 2 0 1 0 4 0a2 2 0 1 0-4 0M7 8v8m2 2h6a2 2 0 0 0 2-2v-5m-3 3 3-3 3 3"/>"#;
const GIT_FORK: &str = r#"<path d="M10 18a2 2 0 1 0 4 0a2 2 0 1 0-4 0M5 6a2 2 0 1 0 4 0a2 2 0 1 0-4 0M15 6a2 2 0 1 0 4 0a2 2 0 1 0-4 0M7 8v2a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2V8m-5 4v4"/>"#;

#[cfg(any(test, target_arch = "wasm32"))]
const MENU_ICONS: [&str; 7] = [
    r#"<path d="M22 13V6a2 2 0 0 0-2-2H4a2 2 0 0 0-2 2v12c0 1.1.9 2 2 2h8"/><path d="m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7"/><path d="m16 19 2 2 4-4"/>"#,
    r#"<path d="M3 3h18a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>"#,
    r#"<circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/>"#,
    r#"<path d="M8 2v4"/><path d="M16 2v4"/><path d="M21 13V6a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h8"/><path d="M3 10h18"/><path d="M16 19h6"/><path d="M19 16v6"/>"#,
    r#"<path d="M3 6h18"/><path d="M7 12h10"/><path d="M10 18h4"/>"#,
    r#"<path d="M12.586 2.586A2 2 0 0 0 11.172 2H4a2 2 0 0 0-2 2v7.172a2 2 0 0 0 .586 1.414l8.704 8.704a2.426 2.426 0 0 0 3.42 0l6.58-6.58a2.426 2.426 0 0 0 0-3.42z"/><circle cx="7.5" cy="7.5" r=".5" fill="currentColor"/>"#,
    r#"<path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/><line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/>"#,
];

pub(super) fn svg_source(paths: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{paths}</svg>"#
    )
}

pub(super) fn with_icon(button: Button, position: ButtonIconPosition, paths: &str) -> Button {
    button.icon(
        position,
        mikui_svg::parse_svg(&svg_source(paths)).expect("valid demo icon"),
    )
}

pub(super) fn button(label: &str, variant: ButtonVariant, size: ButtonSize) -> Button {
    Button::new(label)
        .variant(variant)
        .size(size)
        .on_press(|| {})
}

pub(super) fn icon_button(name: &str, size: ButtonSize, paths: &str) -> Button {
    with_icon(
        button("", Outline, size).accessible_name(name),
        Start,
        paths,
    )
}

fn pair() -> View {
    View::new().class("flex items-center gap-2")
}

fn row(id: &str, height: u32, body: impl mikui_core::components::Component + 'static) -> View {
    let heading = View::new().class("h-6 shrink-0 flex items-center justify-center");
    View::new()
        .class(format!(
            "button-sample-row button-sample-{id} flex flex-col w-full shrink-0 h-{}",
            height / 4
        ))
        .child(heading)
        .child(
            View::new()
                .class(format!(
                    "flex flex-col items-center justify-center w-full shrink-0 h-{}",
                    (height - 24) / 4
                ))
                .child(body),
        )
}

fn sizes() -> View {
    [
        ("Extra Small", Xs, IconXs),
        ("Small", Sm, IconSm),
        ("Default", Default, Icon),
        ("Large", Lg, IconLg),
    ]
    .into_iter()
    .fold(
        View::new().class("flex flex-col gap-8"),
        |column, (label, text_size, icon_size)| {
            column.child(
                pair()
                    .child(button(label, Outline, text_size))
                    .child(icon_button("Submit", icon_size, ARROW_UP_RIGHT)),
            )
        },
    )
}

fn grouped() -> View {
    let snooze = button("Snooze", Outline, Default);
    let snooze = ButtonGroup::new()
        .label("Snooze and more options")
        .child(snooze)
        .child(icon_button("More Options", Icon, MORE_OPTIONS).class("button-sample-more-options"));
    View::new().class("flex flex-col items-center gap-1").child(
        pair()
            .child(icon_button("Go Back", Icon, ARROW_LEFT))
            .child(
                ButtonGroup::new()
                    .label("Archive and report")
                    .child(button("Archive", Outline, Default))
                    .child(button("Report", Outline, Default)),
            )
            .child(snooze),
    )
}

#[cfg(target_arch = "wasm32")]
fn group_menu_model() -> mikui_core::headless::Dropdown {
    use mikui_core::headless::{Dropdown, MenuList};
    Dropdown::builder()
        .item("Mark as Read")
        .item("Archive")
        .item("Snooze")
        .item("Add to Calendar")
        .item("Add to List")
        .submenu(
            "Label As...",
            MenuList::builder()
                .items(["Personal", "Work", "Other"])
                .build(),
        )
        .item("Trash")
        .build()
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn canvas_group_menu_trigger(
    app: &mikui_core::components::Mikui,
) -> Option<mikui_runtime::NodeId> {
    app.tree()
        .nodes()
        .find(|node| node.class.raw() == "button-sample-more-options")
        .map(|node| node.id)
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn canvas_group_menu(
    handle: &mikui_web::canvas::CanvasHandle,
    trigger: mikui_runtime::NodeId,
) -> Result<(), wasm_bindgen::JsValue> {
    use mikui_web::canvas::{CanvasDropdown, CanvasDropdownItem};
    let mut menu = CanvasDropdown::new(trigger, group_menu_model()).submenu_radio(5, 0);
    for (index, paths) in MENU_ICONS.into_iter().enumerate() {
        let icon = mikui_svg::parse_svg(&svg_source(paths)).expect("valid menu icon");
        menu = menu.item(
            index,
            CanvasDropdownItem {
                icon: Some(icon.into()),
                separator_before: matches!(index, 2 | 6),
                destructive: index == 6,
            },
        );
    }
    handle
        .attach_dropdown(menu)
        .map_err(|error| wasm_bindgen::JsValue::from_str(&error.to_string()))
}

/// The DOM dropdown keeps the recipe's real button as its trigger and owns
/// the submenu's pointer, keyboard, and dismissal behavior.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount_group_menu() -> Result<(), wasm_bindgen::JsValue> {
    use mikui_web::dropdown::{DropdownItemVariant, WebDropdown, WebDropdownLayer};
    use std::cell::RefCell;
    use wasm_bindgen::{JsCast, JsValue};

    thread_local! {
        static MENU: RefCell<Option<WebDropdown>> = const { RefCell::new(None) };
    }
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| JsValue::from_str("Button demo document is unavailable"))?;
    let trigger = document
        .query_selector(".button-sample-more-options")?
        .ok_or_else(|| JsValue::from_str("More Options trigger is unavailable"))?;
    let parent = trigger
        .parent_element()
        .ok_or_else(|| JsValue::from_str("More Options group is unavailable"))?;
    let next = trigger.next_sibling();
    let layer = WebDropdownLayer::new(&document)?;
    let menu = WebDropdown::with_trigger(&layer, trigger.dyn_into()?, group_menu_model())?;
    for (index, paths) in MENU_ICONS.into_iter().enumerate() {
        let document = mikui_svg::parse_svg(&svg_source(paths)).expect("valid menu icon");
        menu.set_item_icon(index, 16, &document)?;
    }
    menu.insert_separator_before(2)?;
    menu.insert_separator_before(6)?;
    menu.set_item_variant(6, DropdownItemVariant::Destructive)?;
    menu.set_submenu_radio_value(5, 0)?;
    parent.insert_before(&menu.element(), next.as_ref())?;
    MENU.with_borrow_mut(|slot| *slot = Some(menu));
    Ok(())
}

fn styled_link() -> Button {
    Button::new("Login").variant(Secondary).size(Sm).link("#")
}

pub(crate) fn buttons() -> View {
    View::new()
        .class("flex flex-col w-full")
        .child(row(
            "demo",
            100,
            pair()
                .child(button("Button", Outline, Default))
                .child(icon_button("Submit", Icon, ARROW_UP)),
        ))
        .child(row("size", 280, sizes()))
        .child(row("default", 100, button("Button", Primary, Default)))
        .child(row("outline", 100, button("Outline", Outline, Default)))
        .child(row(
            "secondary",
            100,
            button("Secondary", Secondary, Default),
        ))
        .child(row("ghost", 100, button("Ghost", Ghost, Default)))
        .child(row(
            "destructive",
            100,
            button("Destructive", Destructive, Default),
        ))
        .child(row("link", 100, button("Link", Link, Default)))
        .child(row("icon", 100, icon_button("Upload", Icon, UPLOAD)))
        .child(row(
            "with-icon",
            100,
            pair()
                .child(with_icon(
                    button("New Branch", Outline, Default),
                    Start,
                    GIT_BRANCH,
                ))
                .child(with_icon(button("Fork", Outline, Default), End, GIT_FORK)),
        ))
        .child(row(
            "rounded",
            100,
            pair()
                .child(button("Get Started", Primary, Default).rounded(true))
                .child(icon_button("Submit", Icon, ARROW_UP).rounded(true)),
        ))
        .child(row(
            "spinner",
            100,
            pair()
                .child(button("Generating", Outline, Default).loading(Start))
                .child(button("Downloading", Secondary, Default).loading(End)),
        ))
        .child(row("button-group", 100, grouped()))
        .child(row("as-link", 100, styled_link()))
        .child(row("rtl", 180, super::viewer_rtl::rtl()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn group_menu_icons_are_supported_vector_documents() {
        for (index, paths) in MENU_ICONS.into_iter().enumerate() {
            mikui_svg::parse_svg(&svg_source(paths))
                .unwrap_or_else(|error| panic!("menu icon {index}: {error}"));
        }
    }

    #[test]
    fn button_examples_use_only_component_styles() {
        let app = Mikui::new().child(buttons());
        for node in app.tree().nodes() {
            if let NodeKind::Button(props) = &node.kind {
                // Both backends use this one hook to locate the menu trigger.
                // All other controls must use the public API without CSS classes.
                let trigger = props
                    .details
                    .as_ref()
                    .and_then(|d| d.accessible_name.as_deref())
                    == Some("More Options");
                let expected = if trigger {
                    "button-sample-more-options"
                } else {
                    ""
                };
                assert_eq!(node.class.raw(), expected, "{}", props.label);
            }
        }
    }

    #[test]
    fn documented_sizes_lower_to_distinct_controls() {
        let app = Mikui::new().child(sizes());
        let sizes: Vec<_> = app
            .tree()
            .nodes()
            .filter_map(|node| {
                if let NodeKind::Button(props) = &node.kind {
                    let details = props.details.as_ref().unwrap();
                    if matches!(details.size, Some(IconXs | IconSm | Icon | IconLg)) {
                        assert_eq!(details.accessible_name.as_deref(), Some("Submit"));
                        assert!(details.leading_icon.is_some());
                    }
                    details.size
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(sizes, [Xs, IconXs, Sm, IconSm, Default, Icon, Lg, IconLg]);
    }

    #[test]
    fn canvas_rows_and_button_dimensions_match_the_manifest() {
        use mikui_graphics::{
            walk_app_tree, BlendSpace, Size, WalkOptions, WgpuRendererRegistry, WgpuTheme,
        };
        use mikui_text::CompositeTextSystem;

        let mut fonts = CompositeTextSystem::new();
        let face = fonts
            .register_sfnt_face(
                include_bytes!("../fonts/lato/Lato-Medium.ttf")
                    .as_slice()
                    .into(),
                0,
            )
            .unwrap();
        let app = Mikui::new().child(buttons());
        let tree = app.tree();
        let root = tree.get(tree.root()).unwrap();
        let rows = &tree.get(root.children[0]).unwrap().children;
        let manifest: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-button-rows.json")).unwrap();
        for width in [320.0, 386.0] {
            let options = WalkOptions {
                viewport: Size::new(width, 1760.0),
                theme: WgpuTheme::default(),
                text_system: &fonts,
                slug_font_id: Some(face),
                slug_font_id_bold: None,
                slug_font_id_medium: Some(face),
                caret_visible: true,
                focus_ring_fade_delta: 1.0,
                scroll_offsets: &std::collections::HashMap::new(),
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                root_backdrop: None,
                blend_space: BlendSpace::SrgbDirect,
            };
            let output =
                walk_app_tree(tree, &WgpuRendererRegistry::with_defaults(), &options).unwrap();
            let rect = |id| {
                output
                    .layouts
                    .iter()
                    .find(|layout| layout.node == id)
                    .unwrap()
                    .rect
            };
            let mut y = 0.0;
            for (&row, expected) in rows.iter().zip(&manifest) {
                let height = expected["height"].as_u64().unwrap() as f32;
                assert_eq!(rect(row).origin.y, y, "{}", expected["id"]);
                assert_eq!(rect(row).size.height, height);
                y += height;
            }
            for node in tree.nodes() {
                if let NodeKind::Button(props) = &node.kind {
                    let size = props.details.as_ref().unwrap().size.unwrap();
                    let height = match size {
                        ButtonSize::Inline => 20.0,
                        Xs | IconXs => 24.0,
                        Sm | IconSm => 28.0,
                        Lg | IconLg => 36.0,
                        _ => 32.0,
                    };
                    let bounds = rect(node.id);
                    assert_eq!(bounds.size.height, height, "{}", props.label);
                    if matches!(size, IconXs | IconSm | Icon | IconLg) {
                        assert_eq!(bounds.size.width, bounds.size.height);
                    }
                    assert!(
                        bounds.origin.x >= 0.0 && bounds.width_end() <= width,
                        "{bounds:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn shared_rows_follow_the_viewer_manifest() {
        let app = Mikui::new().child(buttons());
        let tree = app.tree();
        let root = tree.get(tree.root()).unwrap();
        let rows = &tree.get(root.children[0]).unwrap().children;
        let manifest: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-button-rows.json")).unwrap();
        assert_eq!(rows.len(), manifest.len());
        for (row, expected) in rows.iter().zip(manifest) {
            let row = tree.get(*row).unwrap();
            let id = expected["id"].as_str().unwrap();
            let height = expected["height"].as_u64().unwrap() as u32;
            assert!(row
                .class
                .raw()
                .split_whitespace()
                .any(|class| class == format!("button-sample-{id}")));
            assert_eq!(row.resolved.height, Some(height / 4));
        }
    }
}
