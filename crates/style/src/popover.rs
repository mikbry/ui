//! Visual defaults for a non-modal popup and its optional heading.
use crate::{
    element::{Elevation, Paragraph},
    ShadowLayer,
};

pub struct PopoverRecipe {
    pub root: &'static str,
    pub panel: &'static str,
    pub viewport: &'static str,
    pub body: &'static str,
    pub heading: &'static str,
    pub title: &'static str,
    pub title_rhythm: Paragraph,
    pub description: &'static str,
    pub text: &'static str,
    pub text_rhythm: Paragraph,
    pub width: u32,
    pub radius: f32,
    pub padding: u32,
    pub gap: u32,
    pub header_gap: u32,
    pub inset: f32,
    pub side_offset: f32,
    pub align_offset: f32,
    pub elevation: Elevation,
}

pub fn popover(spacious: bool) -> PopoverRecipe {
    let shadow = |offset_y, blur, spread| ShadowLayer {
        offset_x: 0.,
        offset_y,
        blur,
        spread,
        color: [0., 0., 0., 0.1],
    };
    let rhythm = |line_height_em| Paragraph {
        line_height_em,
        balance: false,
    };
    PopoverRecipe {
        root: "flex items-center shrink-0",
        panel: "hidden flex flex-col",
        viewport: "flex flex-col flex-1",
        body: "flex flex-col shrink-0",
        heading: "flex flex-col shrink-0",
        title: if spacious {
            "text-sm font-medium leading-none"
        } else {
            "text-sm font-medium"
        },
        title_rhythm: rhythm(if spacious { 1. } else { 20. / 14. }),
        description: "text-sm text-muted-foreground",
        text: "text-sm",
        text_rhythm: rhythm(20. / 14.),
        width: 288,
        radius: 10.,
        padding: 10,
        gap: if spacious { 16 } else { 10 },
        header_gap: if spacious { 8 } else { 2 },
        inset: 5.,
        side_offset: 4.,
        align_offset: 0.,
        elevation: Elevation {
            ring_width: 1.,
            ring_alpha: 0.1,
            shadows: [shadow(4., 6., -1.), shadow(2., 4., -2.)],
        },
    }
}
