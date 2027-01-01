//! Shared measurement and paint for single keycaps and keyboard chords.

use crate::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
use crate::scene::Quad;
use crate::theme::WgpuTheme;
use crate::types::{CornerRadii, FontWeight, Point, Rect, Size, TextAlign, TextStyle};
use mikui_core::{components::kbd, error::MikuiError};
use mikui_runtime::Node;
use mikui_text::{FontId, TextSystem};
use serde_json::Value;

const HEIGHT: f32 = 20.0;
const GAP: f32 = 4.0;
const PAD: f32 = 4.0;

/// Use the same advances in both passes. A separator is unboxed and gets
/// the group gap on both sides, just like a span between two DOM keycaps.
pub(crate) fn layout(
    props: &Value,
    theme: &WgpuTheme,
    system: &dyn TextSystem,
    font: Option<FontId>,
    mut paint: impl FnMut(&str, bool, f32, f32, TextStyle),
) -> Size {
    let mut x = 0.0;
    let mut place = |text: &str, cap: bool| {
        let style = TextStyle {
            align: TextAlign::Center,
            font_size_px: 12.0,
            line_height_px: 16.0,
            weight: FontWeight::Medium,
            color: if cap {
                theme.tokens.muted_foreground
            } else {
                theme.tokens.body_foreground
            },
            ..theme.body_style()
        };
        let advance = super::measure_label_width(
            system,
            font.unwrap_or(FontId::BITMAP),
            style.font_size_px,
            style.line_height_px,
            text,
        )
        .ceil();
        let width = if cap {
            (advance + 2.0 * PAD).max(HEIGHT)
        } else {
            advance
        };
        if x > 0.0 {
            x += GAP;
        }
        paint(text, cap, x, width, style);
        x += width;
    };
    for (index, key) in kbd::labels(props).enumerate() {
        if index > 0 {
            if let Some(separator) = kbd::separator(props) {
                place(separator, false);
            }
        }
        place(key, true);
    }
    Size::new(x, if x > 0.0 { HEIGHT } else { 0.0 })
}

pub(crate) struct KbdRenderer(pub &'static str);

impl WgpuRenderable for KbdRenderer {
    fn type_name(&self) -> &str {
        self.0
    }

    fn render(
        &self,
        _: &Node,
        props: &Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, MikuiError> {
        let theme = ctx.theme;
        let size = layout(
            props,
            theme,
            ctx.text_system,
            ctx.slug_font_id,
            |text, cap, offset, width, style| {
                let x = ctx.content_x + offset;
                let y = ctx.cursor_y;
                if cap {
                    super::rounded_chrome::emit_rounded_chrome(
                        ctx.scene,
                        Quad {
                            rect: Rect::new(Point::new(x, y), Size::new(width, HEIGHT)),
                            fill: theme.tokens.muted,
                            corner_radii: CornerRadii::all(theme.tokens.spacing.radius_tight),
                            stroke: None,
                        },
                    );
                }
                let h = style.line_height_px;
                let rect = Rect::new(Point::new(x, y + (HEIGHT - h) / 2.0), Size::new(width, h));
                super::label(ctx.scene, rect, text, style);
            },
        );
        ctx.cursor_y += size.height;
        Ok(WgpuRenderOutcome::ChildrenHandled)
    }
}
