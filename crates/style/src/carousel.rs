//! Geometry and caption treatment for the standard Carousel.

/// Spacing and width constraints in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CarouselRecipe {
    pub gap: u16,
    pub inset: u16,
    pub control_gap: u16,
    pub control_size: u16,
    pub compact_width: u16,
    pub standard_width: u16,
    pub expanded_width: u16,
    pub vertical_height: u16,
    pub caption_gap: u16,
    pub caption_class: &'static str,
}

pub fn carousel() -> CarouselRecipe {
    CarouselRecipe {
        gap: 16,
        inset: 4,
        control_gap: 20,
        control_size: 28,
        compact_width: 192,
        standard_width: 320,
        expanded_width: 384,
        vertical_height: 270,
        caption_gap: 8,
        caption_class: "text-center text-sm text-muted-foreground",
    }
}

impl CarouselRecipe {
    /// The frame includes room for both controls on the horizontal axis.
    pub fn frame_width(self, viewport: f32, vertical: bool, multiple: bool) -> u32 {
        if vertical {
            return u32::from(self.standard_width);
        }
        let width = if viewport < 640.0 {
            self.compact_width
        } else if multiple && viewport >= 768.0 {
            self.expanded_width
        } else {
            self.standard_width
        };
        u32::from(width) + 2 * (u32::from(self.control_size) + u32::from(self.control_gap))
    }
}
