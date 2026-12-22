//! Stacked portrait presentation and responsive thresholds.

#[derive(Clone, Copy, PartialEq)]
pub struct GroupRecipe {
    pub class: &'static str,
    pub expand_at: f32,
}

pub fn group() -> GroupRecipe {
    GroupRecipe {
        class: "avatar-group flex items-center -space-x-2",
        expand_at: 640.0,
    }
}

/// Diameter of the corner indicator in logical pixels.
pub fn badge_side(pixels: u32) -> u32 {
    match pixels {
        ..=24 => 8,
        25..=32 => 10,
        _ => 12,
    }
}
