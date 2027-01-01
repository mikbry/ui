//! The shared Mik/ui recipe for the Base UI Button page.

use mikui_core::components::{Button, ButtonIconPosition, ButtonSize, View};
use mikui_core::headless::ButtonVariant;

use super::viewer_button_examples as examples;

// Lucide (ISC, https://github.com/lucide-icons/lucide).
pub(super) const PLUS: &str = r#"<path d="M5 12h14M12 5v14"/>"#;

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

fn row(id: &str, height: u32, body: impl mikui_core::components::Component + 'static) -> View {
    View::new()
        .class(format!(
            "button-sample-row button-sample-{id} flex flex-col w-full shrink-0 h-{}",
            height / 4
        ))
        .child(super::viewer_rows::row_top(id == "demo"))
        .child(
            View::new()
                .class(format!(
                    "flex flex-col items-center justify-center w-full shrink-0 h-{}",
                    (height - 24) / 4
                ))
                .child(body),
        )
}

pub(crate) fn buttons() -> View {
    View::new()
        .class("flex flex-col w-full")
        .child(row("demo", 100, examples::demo()))
        .child(row("size", 280, examples::size()))
        .child(row("default", 100, examples::default()))
        .child(row("outline", 100, examples::outline()))
        .child(row("secondary", 100, examples::secondary()))
        .child(row("ghost", 100, examples::ghost()))
        .child(row("destructive", 100, examples::destructive()))
        .child(row("link", 100, examples::link()))
        .child(row("icon", 100, examples::icon()))
        .child(row("with-icon", 100, examples::with_icon()))
        .child(row("rounded", 100, examples::rounded()))
        .child(row("spinner", 100, examples::spinner()))
        .child(row("button-group", 100, examples::button_group()))
        .child(row("as-link", 100, examples::as_link()))
        .child(row("rtl", 180, super::viewer_rtl::rtl()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;
    use ButtonSize::{Default, Icon, IconLg, IconSm, IconXs, Lg, Sm, Xs};

    #[test]
    fn group_menu_icons_are_supported_vector_documents() {
        // Each icon is parsed, or the example panics, while it is built.
        let app = Mikui::new().child(examples::button_group());
        let icons = app
            .tree()
            .nodes()
            .filter(|node| matches!(node.kind, NodeKind::Icon(..)))
            .count();
        // Seven entry icons, three choice marks and one submenu chevron.
        assert_eq!(icons, 7 + 3 + 1);
    }

    #[test]
    fn button_examples_use_only_component_styles() {
        let app = Mikui::new().child(buttons());
        for node in app.tree().nodes() {
            if let NodeKind::Button(props) = &node.kind {
                assert_eq!(node.class.raw(), "", "{}", props.label);
            }
        }
    }

    #[test]
    fn documented_sizes_lower_to_distinct_controls() {
        let app = Mikui::new().child(examples::size());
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
