//! Joined one-time-code slots. Layout values are in logical pixels.
use crate::element::{InlineRadii, Outline, Paint, Surface};

pub struct InputOtpRecipe {
    pub root: &'static str,
    pub row: &'static str,
    pub group: &'static str,
    pub slot: &'static str,
    pub character: &'static str,
    pub separator: &'static str,
    pub feedback: &'static str,
    pub anchor: &'static str,
    pub separator_size: u32,
    pub caret: &'static str,
    pub width: u32,
    pub height: u32,
    pub gap: u32,
    pub border: u32,
    pub radius: f32,
    pub disabled_opacity: f32,
}

pub fn input_otp(large: bool) -> InputOtpRecipe {
    InputOtpRecipe {
        root: "flex flex-col items-center gap-2",
        row: "flex items-center",
        group: "flex items-center",
        slot: "flex items-center justify-center",
        character: if large { "text-xl" } else { "text-sm" },
        separator: if large {
            "flex items-center justify-center w-6 shrink-0"
        } else {
            "flex items-center justify-center w-4 shrink-0"
        },
        separator_size: if large { 24 } else { 16 },
        anchor: "w-0 h-0",
        caret: "│",
        feedback: "text-center text-sm",
        width: if large { 44 } else { 32 },
        height: if large { 48 } else { 32 },
        gap: if large { 16 } else { 8 },
        border: 1,
        radius: 8.0,
        disabled_opacity: 0.5,
    }
}

impl InputOtpRecipe {
    pub fn row_width(&self, length: usize, separators: usize) -> u32 {
        self.width
            .saturating_mul(length as u32)
            .saturating_add((self.separator_size + 2 * self.gap).saturating_mul(separators as u32))
    }

    pub fn intrinsic_class(&self, width: u32) -> String {
        format!("w-{}", width / 4)
    }

    pub fn corners(&self, first: bool, last: bool) -> InlineRadii {
        let inset = self.radius - self.border as f32;
        InlineRadii {
            start: if first { inset } else { 0.0 },
            end: if last { inset } else { 0.0 },
        }
    }

    pub fn outline(&self, invalid: bool) -> Outline {
        Outline {
            width: if invalid { 3.0 } else { 0.0 },
            color: Paint::DestructiveTint {
                light: 0.2,
                dark: 0.4,
            },
        }
    }

    pub fn frame(&self, invalid: bool) -> Surface {
        Surface {
            fill: if invalid {
                Paint::Destructive
            } else {
                Paint::Border
            },
            radius: self.radius,
            stroke: None,
        }
    }

    pub fn cell(&self, active: bool, invalid: bool) -> Surface {
        let color = if invalid {
            Paint::Destructive
        } else {
            Paint::ForegroundTint(0.5)
        };
        Surface {
            fill: Paint::Background,
            radius: 0.0,
            stroke: active.then_some((color, 2.0)),
        }
    }
}
