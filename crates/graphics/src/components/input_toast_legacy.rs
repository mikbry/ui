//! Frozen pre-port paint oracle. Does not call the production chrome helper.
use super::*;
use crate::components::text_field::glyph_offsets;
use crate::scene::{Shadow, Text};
use crate::types::HitRegion;
use mikui_text::TextSystem;
const FULL_HEIGHT: f32 = 56.0;
const MINIMISED_HEIGHT: f32 = 28.0;
const GAP: f32 = 8.0;
const BUTTON_SIZE: f32 = 18.0;
const BUTTON_GAP: f32 = 6.0;
fn input_box(scene: &mut Scene, rect: Rect, style: &InputStyle) {
    scene.quad(Quad {
        rect,
        fill: style.fill,
        corner_radii: CornerRadii::all(style.corner_radius),
        stroke: Some(Stroke {
            color: style.stroke,
            width: style.stroke_width,
        }),
    });
}
fn char_index(text: &str, byte_idx: usize) -> usize {
    text[..byte_idx].chars().count()
}
fn emit_shadow(scene: &mut Scene, shadow: Shadow) {
    scene.shadow(shadow);
}
pub fn text_field(scene: &mut Scene, rect: Rect, value: impl Into<String>, style: InputStyle) {
    input_box(scene, rect, &style);
    let text_rect = rect.inset(style.padding);
    let text_style = TextStyle {
        align: TextAlign::End,
        color: style.text_color,
        ..style.text_style
    };
    label(scene, text_rect, value, text_style);
}
pub fn text_field_editable(
    scene: &mut Scene,
    rect: Rect,
    state: &TextEditState,
    style: InputStyle,
    text_system: &dyn TextSystem,
    font_id: FontId,
    caret_visible: bool,
) -> Rect {
    input_box(scene, rect, &style);
    let text_rect = rect.inset(style.padding);
    let text_style = TextStyle {
        align: TextAlign::Start,
        color: style.text_color,
        ..style.text_style
    };
    let text = state.text();
    let offsets = glyph_offsets(text_system, text, font_id, &text_style);
    let max_x = text_rect.origin.x + text_rect.size.width;
    let x_for =
        |byte_idx: usize| (text_rect.origin.x + offsets[char_index(text, byte_idx)]).min(max_x);

    let selection = state.composing_selection().or_else(|| state.selection());
    let highlight_rect = selection.map(|(start, end)| {
        let x0 = x_for(start);
        let x1 = x_for(end);
        Rect::new(
            Point::new(x0, text_rect.origin.y),
            Size::new((x1 - x0).max(0.0), text_rect.size.height),
        )
    });

    match highlight_rect.filter(|r| r.size.width > 0.0 && r.size.height > 0.0) {
        Some(highlight_rect) => {
            use crate::scene::SelectionPass;

            scene.push_selection_pass(highlight_rect, SelectionPass::PlainLeft);
            label(scene, text_rect, text, text_style);
            scene.pop_clip();

            scene.push_selection_pass(highlight_rect, SelectionPass::PlainRight);
            label(scene, text_rect, text, text_style);
            scene.pop_clip();

            scene.push_selection_pass(highlight_rect, SelectionPass::Top);
            label(scene, text_rect, text, text_style);
            scene.pop_clip();

            scene.push_selection_pass(highlight_rect, SelectionPass::Bottom);
            label(scene, text_rect, text, text_style);
            scene.pop_clip();

            scene.push_selection_pass(highlight_rect, SelectionPass::Selected);
            const OVERSIZE_MARGIN: f32 = 10_000.0;
            scene.quad(Quad {
                rect: Rect::new(
                    Point::new(
                        highlight_rect.origin.x - OVERSIZE_MARGIN,
                        highlight_rect.origin.y - OVERSIZE_MARGIN,
                    ),
                    Size::new(
                        highlight_rect.size.width + 2.0 * OVERSIZE_MARGIN,
                        highlight_rect.size.height + 2.0 * OVERSIZE_MARGIN,
                    ),
                ),
                fill: style.selection_fill,
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
            let selected_text_style = TextStyle {
                color: style.selected_text_color,
                ..text_style
            };
            label(scene, text_rect, text, selected_text_style);
            scene.pop_clip();
        }
        None => label(scene, text_rect, text, text_style),
    }

    if let Some((start, end)) = state.composing() {
        let x0 = x_for(start);
        let x1 = x_for(end);
        let underline_width = (x1 - x0).max(text_style.font_size_px * 0.125);
        scene.quad(Quad {
            rect: Rect::new(
                Point::new(x0, text_rect.height_end() - 1.0),
                Size::new(underline_width, 1.0),
            ),
            fill: style.caret_color,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
    }

    if caret_visible {
        let x = x_for(state.caret());
        scene.quad(Quad {
            rect: Rect::new(
                Point::new(x, text_rect.origin.y),
                Size::new(1.0, text_rect.size.height),
            ),
            fill: style.caret_color,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
    }

    text_rect
}
pub fn toast_stack<T>(
    scene: &mut Scene,
    layout: &mut PanelLayout<T>,
    region: Rect,
    stack: &ToastStack,
    theme: &WgpuTheme,
    to_target: impl Fn(ToastTarget) -> T,
) -> Vec<(ToastId, Rect)> {
    let mut rects = Vec::with_capacity(stack.active().len());
    let mut y = region.origin.y;

    for toast in stack.active().iter().rev() {
        let height = if toast.minimised {
            MINIMISED_HEIGHT
        } else {
            FULL_HEIGHT
        };
        if y + height > region.height_end() {
            break;
        }

        let style = theme.toast_style(toast.variant);
        let buttons_width = BUTTON_SIZE * 2.0 + BUTTON_GAP;
        if region.size.width <= style.padding.left + style.padding.right + buttons_width {
            break;
        }

        let rect = Rect::new(
            Point::new(region.origin.x, y),
            Size::new(region.size.width, height),
        );

        emit_shadow(
            scene,
            Shadow {
                rect,
                blur_radius: style.shadow.blur_radius,
                spread: style.shadow.spread,
                color: style.shadow.color,
                corner_radii: CornerRadii::all(style.corner_radius),
                offset_x: style.shadow.offset_x,
                offset_y: style.shadow.offset_y,
            },
        );
        scene.quad(Quad {
            rect,
            fill: style.fill,
            corner_radii: CornerRadii::all(style.corner_radius),
            stroke: Some(Stroke {
                color: style.stroke,
                width: style.stroke_width,
            }),
        });

        let label_height = style.label_style.line_height_px;
        let message_width =
            rect.size.width - style.padding.left - style.padding.right - buttons_width;
        scene.text(Text {
            rect: Rect::new(
                Point::new(
                    rect.origin.x + style.padding.left,
                    rect.origin.y + (height - label_height) * 0.5,
                ),
                Size::new(message_width, label_height),
            ),
            content: toast.message.clone(),
            style: style.label_style,
        });

        let button_style = TextStyle {
            align: TextAlign::Center,
            ..style.label_style
        };
        let minimise_rect = Rect::new(
            Point::new(
                rect.width_end() - style.padding.right - BUTTON_SIZE * 2.0 - BUTTON_GAP,
                rect.origin.y + (height - BUTTON_SIZE) * 0.5,
            ),
            Size::new(BUTTON_SIZE, BUTTON_SIZE),
        );
        let dismiss_rect = Rect::new(
            Point::new(
                rect.width_end() - style.padding.right - BUTTON_SIZE,
                rect.origin.y + (height - BUTTON_SIZE) * 0.5,
            ),
            Size::new(BUTTON_SIZE, BUTTON_SIZE),
        );
        label(
            scene,
            minimise_rect,
            if toast.minimised { "+" } else { "-" },
            button_style,
        );
        label(scene, dismiss_rect, "x", button_style);

        layout.hit_regions.push(HitRegion {
            rect,
            target: to_target(ToastTarget::MarkRead(toast.id)),
        });
        layout.hit_regions.push(HitRegion {
            rect: minimise_rect,
            target: to_target(ToastTarget::ToggleMinimise(toast.id)),
        });
        layout.hit_regions.push(HitRegion {
            rect: dismiss_rect,
            target: to_target(ToastTarget::Dismiss(toast.id)),
        });

        rects.push((toast.id, rect));
        y += height + GAP;
    }

    rects
}
