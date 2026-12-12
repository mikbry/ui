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
