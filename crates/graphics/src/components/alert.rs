//! Generic shadcn-aligned `Alert` atom (#582) — a bordered callout box with
//! a title and description. Two variants (`Default`, `Destructive`).

use crate::theme::WgpuTheme;
use crate::types::{Color, CornerRadii, Point, Quad, Rect, Scene, Size, Stroke, Text, TextStyle};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AlertVariant {
    #[default]
    Default,
    Destructive,
}

const PADDING_PX: f32 = 12.0;
const TITLE_DESCRIPTION_GAP_PX: f32 = 4.0;

/// Paint the chrome for an Alert whose message and action use ordinary child
/// layout, then let those children inherit its foreground and backdrop.
pub(crate) fn paint_alert_container(
    ctx: &mut crate::bridge::WgpuRenderCtx<'_>,
    props: &serde_json::Value,
) {
    let tokens = &ctx.theme.tokens;
    let palette = props
        .get("palette")
        .and_then(mikui_runtime::AlertPalette::from_wire);
    let (fill, foreground, border) = if let Some(palette) = palette {
        let surface = tokens.surface;
        let dark = surface.r * 0.2126 + surface.g * 0.7152 + surface.b * 0.0722 < 0.5;
        let colors = if dark { palette.dark } else { palette.light };
        let rgb = |[r, g, b]: [u8; 3]| {
            Color::rgba(
                f32::from(r) / 255.0,
                f32::from(g) / 255.0,
                f32::from(b) / 255.0,
                1.0,
            )
        };
        (
            rgb(colors.background),
            rgb(colors.foreground),
            rgb(colors.border),
        )
    } else {
        let foreground = match props.get("variant").and_then(|value| value.as_str()) {
            Some("destructive") => tokens.destructive,
            _ => tokens.surface_foreground,
        };
        (tokens.card_fill, foreground, tokens.border)
    };

    let size = ctx.resolved_size.unwrap_or(Size::new(0.0, 0.0));
    ctx.scene.quad(Quad {
        rect: Rect::new(Point::new(ctx.content_x, ctx.cursor_y), size),
        fill,
        corner_radii: CornerRadii::all(tokens.spacing.radius_relaxed),
        stroke: Some(Stroke {
            color: border,
            width: 1.0,
        }),
    });
    ctx.current_foreground = foreground;
    ctx.current_background = super::composite_over(fill, ctx.current_background, ctx.blend_space);
}

/// Emit an alert into `scene` at `rect`. The caller picks the rect so this
/// atom can be laid out by the parent — mirrors [`super::badge::badge`]'s
/// shape.
pub fn alert(
    scene: &mut Scene,
    rect: Rect,
    title: &str,
    description: &str,
    variant: AlertVariant,
    theme: &WgpuTheme,
) {
    let (border, foreground) = match variant {
        AlertVariant::Default => (theme.tokens.border, theme.tokens.surface_foreground),
        AlertVariant::Destructive => (theme.tokens.destructive, theme.tokens.destructive),
    };

    scene.quad(Quad {
        rect,
        fill: Color {
            a: 0.0,
            ..theme.tokens.surface
        },
        corner_radii: CornerRadii::all(8.0),
        stroke: Some(Stroke {
            color: border,
            width: 1.0,
        }),
    });

    let title_style = TextStyle {
        color: foreground,
        ..theme.title_style()
    };
    let title_height = title_style.line_height_px;
    let content_x = rect.origin.x + PADDING_PX;
    let content_width = (rect.size.width - PADDING_PX * 2.0).max(0.0);
    let title_y = rect.origin.y + PADDING_PX;
    scene.text(Text {
        rect: Rect::new(
            Point::new(content_x, title_y),
            Size::new(content_width, title_height),
        ),
        content: title.to_string(),
        style: title_style,
    });

    if !description.is_empty() {
        let description_style = TextStyle {
            color: theme.tokens.muted_foreground,
            ..theme.body_style()
        };
        let description_y = title_y + title_height + TITLE_DESCRIPTION_GAP_PX;
        scene.text(Text {
            rect: Rect::new(
                Point::new(content_x, description_y),
                Size::new(content_width, description_style.line_height_px),
            ),
            content: description.to_string(),
            style: description_style,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Primitive, Size as SceneSize};

    fn scene() -> Scene {
        Scene::new(SceneSize::new(400.0, 200.0))
    }

    fn quads(scene: &Scene) -> Vec<&Quad> {
        scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) => Some(q),
                _ => None,
            })
            .collect()
    }

    fn texts(scene: &Scene) -> Vec<&Text> {
        scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t) => Some(t),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn composed_alert_wraps_and_keeps_its_action_hittable_in_rtl() {
        use crate::bridge::WgpuRendererRegistry;
        use crate::walker::{walk_app_tree, WalkOptions};
        use mikui_core::components::{Alert, AlertVariant, Button, Mikui};
        use mikui_core::layout::Direction;
        use std::collections::HashMap;

        let description = "Review your profile settings to continue using all available features and receive the latest updates.";
        let app = Mikui::new().child(
            Alert::new("Attention")
                .description(description)
                .variant(AlertVariant::Warning)
                .direction(Direction::Rtl)
                .icon(mikui_runtime::status_document(false))
                .action(Button::new("Enable").on_press(|| {}))
                .class("w-64"),
        );
        let tree = app.tree();
        let alert = tree.get(tree.root()).unwrap().children[0];
        let row = tree.get(tree.get(alert).unwrap().children[0]).unwrap();
        let icon = row.children[0];
        let copy = row.children[1];
        let action = tree.get(row.children[2]).unwrap().children[0];
        let text_system = mikui_text::BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(280.0, 360.0),
            theme: WgpuTheme::dark(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: crate::components::BlendSpace::Linear,
        };
        let output = walk_app_tree(tree, &WgpuRendererRegistry::with_defaults(), &options).unwrap();
        let rect = |id| {
            output
                .layouts
                .iter()
                .find(|layout| layout.node == id)
                .unwrap()
                .rect
        };
        assert_eq!(rect(alert).size.width, 256.0);
        assert!(rect(alert).size.height > 60.0);
        assert!(rect(action).width_end() <= rect(copy).origin.x);
        assert!(rect(copy).width_end() <= rect(icon).origin.x);
        let hit = crate::pointer::hit_test(&output.hit_tests, rect(action).center()).unwrap();
        assert_eq!(hit.node, action);
        assert!(hit.action.is_some());
        let chrome = quads(&output.scene)
            .into_iter()
            .find(|quad| quad.rect == rect(alert))
            .unwrap();
        let [red, green, blue] = mikui_runtime::AlertPalette::WARNING.dark.background;
        assert_eq!(
            chrome.fill,
            Color::rgb(
                f32::from(red) / 255.0,
                f32::from(green) / 255.0,
                f32::from(blue) / 255.0
            )
        );
        let body = texts(&output.scene)
            .into_iter()
            .find(|text| text.content == description)
            .unwrap();
        assert!(body.rect.size.height > body.style.line_height_px);
    }

    #[test]
    fn emits_a_border_quad_and_title_text() {
        let theme = WgpuTheme::default();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(320.0, 60.0));
        let mut s = scene();
        alert(&mut s, rect, "Heads up!", "", AlertVariant::Default, &theme);
        assert_eq!(quads(&s).len(), 1);
        let labels = texts(&s);
        assert_eq!(
            labels.len(),
            1,
            "no description means only the title renders"
        );
        assert_eq!(labels[0].content, "Heads up!");
    }

    #[test]
    fn emits_title_and_description_when_both_are_set() {
        let theme = WgpuTheme::default();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(320.0, 60.0));
        let mut s = scene();
        alert(
            &mut s,
            rect,
            "Heads up!",
            "Something needs attention.",
            AlertVariant::Default,
            &theme,
        );
        let labels = texts(&s);
        assert_eq!(labels.len(), 2);
        assert_eq!(labels[1].content, "Something needs attention.");
    }

    #[test]
    fn destructive_variant_uses_the_destructive_border_color() {
        let theme = WgpuTheme::default();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(320.0, 60.0));
        let mut s = scene();
        alert(&mut s, rect, "Error", "", AlertVariant::Destructive, &theme);
        assert_eq!(quads(&s)[0].stroke.unwrap().color, theme.tokens.destructive);
    }
}
