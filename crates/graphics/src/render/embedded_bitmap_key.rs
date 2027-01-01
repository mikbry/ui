//! Exact comparison of the bounded, typed snapshots retained by TriangleGeometry.
//! Keep public scene equality and the inputs passed to tessellation unchanged.

use crate::types::{
    Backdrop, Color, CornerRadii, DisabledLayerMarker, Icon, NodeTransform, Point, Primitive, Quad,
    Rect, Shadow, Size, Stroke, Text, TextStyle,
};

pub(super) trait BitmapKeyEq {
    fn bitmap_key_eq(&self, other: &Self) -> bool;
}

impl BitmapKeyEq for f32 {
    fn bitmap_key_eq(&self, other: &Self) -> bool {
        // TextSystem::layout can distinguish signed zeros. Even identical NaNs
        // must continue to miss, as they did with derived PartialEq.
        !self.is_nan() && self.to_bits() == other.to_bits()
    }
}

// Destructure exhaustively so adding a field requires a key decision. Fields
// after the semicolon have ordinary exact equality (IDs, enums and strings).
macro_rules! key_fields {
    ($ty:ident, $($field:ident),+ $(; $($plain:ident),+)?) => {
        impl BitmapKeyEq for $ty {
            fn bitmap_key_eq(&self, other: &Self) -> bool {
                let Self { $($field,)+ $($($plain,)+)? } = self;
                $($field.bitmap_key_eq(&other.$field))&&+
                    $($(&& *$plain == other.$plain)+)?
            }
        }
    };
}

key_fields!(Point, x, y);
key_fields!(Size, width, height);
key_fields!(Rect, origin, size);
key_fields!(Color, r, g, b, a);
key_fields!(CornerRadii, top_left, top_right, bottom_right, bottom_left);
key_fields!(Stroke, color, width);
key_fields!(Quad, rect, fill, corner_radii, stroke);
key_fields!(
    Shadow,
    rect,
    blur_radius,
    spread,
    color,
    corner_radii,
    offset_x,
    offset_y
);
key_fields!(Backdrop, rect, corner_radii, blur_radius, tint);
key_fields!(NodeTransform, pivot, rotation, scale, opacity);
key_fields!(DisabledLayerMarker, rect, opacity);
key_fields!(TextStyle, font_size_px, line_height_px, color; font, align, weight, base_direction);
key_fields!(Text, rect, style; content);
key_fields!(Icon, rect, tint; icon);

impl BitmapKeyEq for Option<Stroke> {
    fn bitmap_key_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Some(a), Some(b)) => a.bitmap_key_eq(b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl BitmapKeyEq for Primitive {
    fn bitmap_key_eq(&self, other: &Self) -> bool {
        use Primitive::*;
        match (self, other) {
            (Text(a), Text(b)) => a.bitmap_key_eq(b),
            (Quad(a), Quad(b)) => a.bitmap_key_eq(b),
            (Shadow(a), Shadow(b)) => a.bitmap_key_eq(b),
            (Icon(a), Icon(b)) => a.bitmap_key_eq(b),
            (PushClip(a), PushClip(b)) => a.bitmap_key_eq(b),
            (PushClipRounded(a, ar), PushClipRounded(b, br)) => {
                a.bitmap_key_eq(b) && ar.bitmap_key_eq(br)
            }
            (PushSelectionPass(a, ap), PushSelectionPass(b, bp)) => a.bitmap_key_eq(b) && ap == bp,
            (PushTransform(a), PushTransform(b)) => a.bitmap_key_eq(b),
            (PushLayer(a), PushLayer(b)) => a.bitmap_key_eq(b),
            (Backdrop(a), Backdrop(b)) => a.bitmap_key_eq(b),
            (
                BackdropWithShadow {
                    backdrop: a,
                    shadow: sa,
                },
                BackdropWithShadow {
                    backdrop: b,
                    shadow: sb,
                },
            ) => a.bitmap_key_eq(b) && sa.bitmap_key_eq(sb),
            (Scrim(a), Scrim(b)) => {
                a.rect.bitmap_key_eq(&b.rect)
                    && a.fallback.bitmap_key_eq(&b.fallback)
                    && a.color.bitmap_key_eq(&b.color)
                    && a.sigma.to_bits() == b.sigma.to_bits()
            }
            (PushTextSmoothing(a), PushTextSmoothing(b)) => a == b,
            (PopClip, PopClip)
            | (PopTransform, PopTransform)
            | (PopTextSmoothing, PopTextSmoothing)
            | (PopLayer, PopLayer) => true,
            // Different variants and anything outside TriangleGeometry::eligible.
            _ => false,
        }
    }
}
