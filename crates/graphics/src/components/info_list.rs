//! `info_list` — vertical list of lines under a title inside a panel.
//!
//! The familiar "mode / status / history" card: a [`panel`](super::panel) with
//! a title row followed by one body line per entry. Kept for existing overlay
//! code; new panels should compose [`titled_panel`](super::titled_panel) +
//! [`label`](super::label) directly.

use crate::scene::Scene;
use crate::theme::WgpuTheme;
use crate::types::{Point, Rect, Size};

use super::{label, panel};

/// Vertical list of lines under a title inside a panel — the familiar
/// "mode / status / history" card. Kept for existing overlay code; new
/// panels should compose [`titled_panel`](super::titled_panel) +
/// [`label`](super::label) directly.
pub fn info_list(
    scene: &mut Scene,
    rect: Rect,
    title: &str,
    lines: &[impl AsRef<str>],
    theme: &WgpuTheme,
) {
    let content = panel(scene, rect, theme.panel_compact());
    let title_style = theme.title_style();
    label(
        scene,
        Rect::new(
            content.origin,
            Size::new(content.size.width, title_style.line_height_px),
        ),
        title,
        title_style,
    );

    let body_style = theme.body_style();
    let mut y = content.origin.y + title_style.line_height_px + 6.0;
    for line in lines {
        label(
            scene,
            Rect::new(
                Point::new(content.origin.x, y),
                Size::new(content.size.width, body_style.line_height_px),
            ),
            line.as_ref(),
            body_style,
        );
        y += body_style.line_height_px + 2.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Primitive;

    #[test]
    fn info_list_delegates_chrome_and_shadow_to_panel_before_text() {
        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            for x in [20.0, 20.25] {
                let mut scene = Scene::new(Size::new(800.0, 600.0));
                let mut panel_scene = Scene::new(scene.viewport);
                let bounds = Rect::new(Point::new(x, 20.0), Size::new(260.0, 140.0));
                let content = panel(&mut panel_scene, bounds, theme.panel_compact());
                info_list(
                    &mut scene,
                    bounds,
                    "Status",
                    &["Plan view", "Undo Ctrl+Z"],
                    &theme,
                );

                let (chrome, text) = scene.primitives.split_at(panel_scene.primitives.len());
                assert_eq!(chrome, panel_scene.primitives);
                assert!(matches!(chrome[0], Primitive::Shadow(_)));
                if cfg!(feature = "slug") && x == 20.0 {
                    #[cfg(feature = "slug")]
                    assert!(matches!(chrome[1], Primitive::VectorPathWithBorder { .. }));
                } else {
                    assert!(matches!(chrome[1], Primitive::Quad(_)));
                }
                let [Primitive::Text(title), Primitive::Text(first), Primitive::Text(second)] =
                    text
                else {
                    panic!("expected title and two body lines after panel chrome");
                };
                assert_eq!(title.content, "Status");
                assert_eq!(title.rect.origin, content.origin);
                assert_eq!(first.content, "Plan view");
                assert_eq!(first.rect.origin.y, title.rect.height_end() + 6.0);
                assert_eq!(second.content, "Undo Ctrl+Z");
                assert_eq!(second.rect.origin.y, first.rect.height_end() + 2.0);
            }
        }
    }
}
