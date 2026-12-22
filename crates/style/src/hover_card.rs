//! Presentation for anchored preview content.

use crate::{element::Elevation, ShadowLayer};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoverCardRecipe {
    pub width: f32,
    pub padding: u32,
    pub radius: f32,
    pub gap: f32,
    pub align_offset: f32,
    pub inset: f32,
    pub body_gap: u32,
    pub detail_gap: u32,
    pub panel: &'static str,
    pub viewport: &'static str,
    pub content: &'static str,
    pub heading: &'static str,
    pub title: &'static str,
    pub body: &'static str,
    pub muted_body: &'static str,
    pub detail: &'static str,
    pub elevation: Elevation,
}

pub fn hover_card() -> HoverCardRecipe {
    let shadow = |offset_y, blur, spread| ShadowLayer {
        offset_x: 0.0,
        offset_y,
        blur,
        spread,
        color: [0.0, 0.0, 0.0, 0.1],
    };
    HoverCardRecipe {
        width: 256.0,
        padding: 10,
        radius: 8.0,
        gap: 4.0,
        align_offset: 4.0,
        inset: 4.0,
        body_gap: 4,
        detail_gap: 2,
        panel: "flex flex-col",
        viewport: "flex flex-col flex-1",
        content: "flex flex-col shrink-0",
        heading: "text-sm font-medium",
        title: "text-sm font-semibold",
        body: "text-sm",
        muted_body: "text-sm text-muted-foreground",
        detail: "mt-1 text-xs text-muted-foreground",
        elevation: Elevation {
            ring_width: 1.0,
            ring_alpha: 0.1,
            shadows: [shadow(4.0, 6.0, -1.0), shadow(2.0, 4.0, -2.0)],
        },
    }
}
