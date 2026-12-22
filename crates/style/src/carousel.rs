//! Geometry and caption treatment for the standard Carousel.

/// Spacing and width constraints in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CarouselRecipe {
    pub root: &'static str,
    pub slide: &'static str,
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
        root: "flex flex-col items-center",
        slide: "flex flex-col",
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
    pub fn controls(self, vertical: bool) -> &'static str {
        if vertical {
            self.root
        } else {
            "flex items-center"
        }
    }

    pub fn track(self, vertical: bool) -> &'static str {
        if vertical {
            "flex flex-col"
        } else {
            "flex"
        }
    }

    /// Choose the configured slide count at the large viewport breakpoint.
    pub fn visible_count(self, viewport: f32, counts: [usize; 2]) -> usize {
        counts[usize::from(viewport >= 1024.0)]
    }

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
