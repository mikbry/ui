//! Shared sizing for disclosure triggers and panels, in logical pixels.

use crate::element::{HoverUnderline, Underline};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccordionRecipe {
    pub root: &'static str,
    pub panel: &'static str,
    pub border: f32,
    pub padding: f32,
    pub inset: f32,
    pub font_size: f32,
    pub line_height: f32,
    pub icon: f32,
    /// The reference's `hover:underline` on the trigger.
    pub hover_underline: HoverUnderline,
}

pub const fn accordion(bordered: bool) -> AccordionRecipe {
    AccordionRecipe {
        root: if bordered {
            "accordion flex flex-col w-full accordion-bordered border rounded-lg"
        } else {
            "accordion flex flex-col w-full"
        },
        panel: if bordered {
            "accordion-content w-full px-4"
        } else {
            "accordion-content w-full"
        },
        border: 1.0,
        padding: 10.0,
        inset: if bordered { 16.0 } else { 0.0 },
        font_size: 14.0,
        line_height: 20.0,
        icon: 16.0,
        hover_underline: HoverUnderline(Underline::AUTO),
    }
}
