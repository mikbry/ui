//! Generic shadcn-aligned `InputOtp` atom (#582) — `length` fixed-size
//! slots, each painted as its own bordered box, one filled character
//! centered per box up to `value`'s current length. The focused slot
//! (index `value.chars().count()`, clamped to the last slot once full)
//! gets a highlighted border when `focused` is `true` — shadcn's own
//! `input-otp.tsx` active-slot ring.

use crate::scene::{Quad, Scene, Stroke, Text};
use crate::theme::WgpuTheme;
use crate::types::{CornerRadii, Point, Rect, Size, TextStyle};

/// Gap between adjacent slots, in logical pixels — also what
/// `crate::walker::WgpuLeafMeasure::measure_custom`'s own `"input_otp"`
/// arm sizes against (re-exported as `INPUT_OTP_SLOT_GAP_PX`, the same
/// "one constant, two call sites" convention `segmented_select`'s own
/// `SEGMENT_WIDTH_PX`/`DEFAULT_HEIGHT_PX` already use for the same
/// paint-vs-measure split), so a width this function paints and the one
/// layout reserved for it can never silently drift apart.
pub const SLOT_GAP_PX: f32 = 8.0;

/// Emit `length` OTP slots into `scene`, `slot_size` square each,
/// starting at `origin`. Returns the total width consumed.
pub fn input_otp(
    scene: &mut Scene,
    origin: Point,
    slot_size: f32,
    value: &str,
    length: usize,
    focused: bool,
    theme: &WgpuTheme,
) -> f32 {
    input_otp_in(
        scene, origin, slot_size, value, length, focused, theme, false,
    )
}

/// [`input_otp`], with the first slot at the right of a right-to-left code, as
/// the page's flex row puts it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn input_otp_in(
    scene: &mut Scene,
    origin: Point,
    slot_size: f32,
    value: &str,
    length: usize,
    focused: bool,
    theme: &WgpuTheme,
    rtl: bool,
) -> f32 {
    let filled: Vec<char> = value.chars().collect();
    let active_index = filled.len().min(length.saturating_sub(1));
    let label_style = TextStyle {
        color: theme.tokens.surface_foreground,
        ..theme.body_style()
    };

    for slot in 0..length {
        let place = if rtl { length - 1 - slot } else { slot };
        let x = origin.x + place as f32 * (slot_size + SLOT_GAP_PX);
        let rect = Rect::new(Point::new(x, origin.y), Size::new(slot_size, slot_size));
        let is_active = focused && slot == active_index;
        scene.quad(Quad {
            rect,
            fill: theme.tokens.surface,
            corner_radii: CornerRadii::all(6.0),
            stroke: Some(Stroke {
                color: if is_active {
                    theme.tokens.primary_ring
                } else {
                    theme.tokens.border
                },
                width: if is_active { 2.0 } else { 1.0 },
            }),
        });
        if let Some(&ch) = filled.get(slot) {
            let glyph_width = label_style.font_size_px * 0.6;
            let text_rect = Rect::new(
                Point::new(
                    x + (slot_size - glyph_width) * 0.5,
                    origin.y + (slot_size - label_style.line_height_px) * 0.5,
                ),
                Size::new(glyph_width, label_style.line_height_px),
            );
            scene.text(Text {
                rect: text_rect,
                content: ch.to_string(),
                style: label_style,
            });
        }
    }

    length as f32 * slot_size + length.saturating_sub(1) as f32 * SLOT_GAP_PX
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Primitive;

    #[test]
    fn emits_one_quad_per_slot_and_one_text_per_filled_character() {
        let theme = WgpuTheme::default();
        let mut s = Scene::new(Size::new(400.0, 80.0));
        input_otp(&mut s, Point::new(0.0, 0.0), 40.0, "12", 4, false, &theme);

        let quads = s
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(_)))
            .count();
        let texts = s
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Text(_)))
            .count();
        assert_eq!(quads, 4, "one box per slot regardless of fill");
        assert_eq!(texts, 2, "one glyph per filled character");
    }

    #[test]
    fn the_active_slot_gets_a_wider_ring_colored_stroke_only_when_focused() {
        let theme = WgpuTheme::default();
        let mut s = Scene::new(Size::new(400.0, 80.0));
        input_otp(&mut s, Point::new(0.0, 0.0), 40.0, "1", 4, true, &theme);

        let quads: Vec<&Quad> = s
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) => Some(q),
                _ => None,
            })
            .collect();
        // Slot index 1 (value.len()) is the active one.
        let active_stroke = quads[1].stroke.expect("active slot has a stroke");
        assert_eq!(active_stroke.color, theme.tokens.primary_ring);
        assert_eq!(active_stroke.width, 2.0);
        let inactive_stroke = quads[0].stroke.expect("inactive slot has a stroke");
        assert_eq!(inactive_stroke.color, theme.tokens.border);
    }

    #[test]
    fn returns_the_total_width_consumed() {
        let theme = WgpuTheme::default();
        let mut s = Scene::new(Size::new(400.0, 80.0));
        let width = input_otp(&mut s, Point::new(0.0, 0.0), 40.0, "", 4, false, &theme);
        assert_eq!(width, 4.0 * 40.0 + 3.0 * SLOT_GAP_PX);
    }
}
