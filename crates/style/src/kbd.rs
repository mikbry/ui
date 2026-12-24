//! Appearance and spacing for inline keyboard labels.

use crate::element::{Paint, Surface};

pub struct KbdRecipe {
    pub cap: &'static str,
    pub label: &'static str,
    pub width_floor: &'static str,
    pub chord: &'static str,
    pub separator: &'static str,
    pub sentence: &'static str,
    pub prose: &'static str,
    pub stack: &'static str,
    pub height: u32,
    pub padding_inline: u32,
    pub gap: u32,
    pub surface: Surface,
}

pub fn kbd(inverted: bool) -> KbdRecipe {
    KbdRecipe {
        cap: "flex flex-col items-center justify-center shrink-0 px-1",
        label: if inverted {
            "text-xs font-medium"
        } else {
            "text-xs font-medium text-muted-foreground"
        },
        width_floor: "w-3 h-0",
        chord: "flex items-center shrink-0 gap-1",
        separator: "text-sm leading-normal",
        sentence: "flex flex-wrap items-center justify-center gap-1",
        prose: "text-sm text-muted-foreground",
        stack: "flex flex-col items-center gap-4",
        height: 20,
        padding_inline: 4,
        gap: 4,
        surface: Surface {
            fill: if inverted {
                Paint::BackgroundTint {
                    light: 0.2,
                    dark: 0.1,
                }
            } else {
                Paint::Muted
            },
            radius: 4.0,
            stroke: None,
        },
    }
}
