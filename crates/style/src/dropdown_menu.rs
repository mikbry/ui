//! Anchored action-list recipe. All lengths are logical pixels.
use crate::element::{Elevation, Paint, Surface};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuWidth {
    #[default]
    Default,
    Narrow,
    Medium,
    Wide,
    Large,
    ExtraLarge,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuRecipe {
    pub elevation: Elevation,
    pub nested_elevation: Elevation,
    pub widths: [u32; 6],
    pub padding: u32,
    pub inset: f32,
    pub offset: f32,
    pub radius: f32,
    pub item_height: u32,
    pub label_height: u32,
    pub rule_height: u32,
    pub line_height: u32,
    pub inline_padding: u32,
    pub icon_size: u32,
    pub gap: u32,
    pub root: &'static str,
    pub viewport: &'static str,
    pub panel: &'static str,
    pub branch: &'static str,
    pub row: &'static str,
    pub label: &'static str,
    pub action: &'static str,
    pub muted: &'static str,
    pub destructive: &'static str,
    pub shortcut: &'static str,
    pub rule: &'static str,
    pub separator: Surface,
    pub highlight: Surface,
    pub danger_highlight: Surface,
}
impl MenuRecipe {
    pub fn mark_slot(&self) -> &'static str {
        "flex items-center justify-center w-4 shrink-0"
    }

    /// Reserve two lines and vertical padding for a composed menu label.
    pub fn row_height(&self, composed: bool) -> u32 {
        if composed {
            self.item_height.saturating_add(14)
        } else {
            self.item_height
        }
    }
    pub fn width(&self, width: MenuWidth) -> u32 {
        self.widths[width as usize]
    }
    pub fn surface(&self, active: bool, destructive: bool) -> Surface {
        let mut style = if destructive {
            self.danger_highlight
        } else {
            self.highlight
        };
        if !active {
            style.fill = Paint::ForegroundTint(0.);
        }
        style
    }
}
pub fn menu() -> MenuRecipe {
    let shadow = |offset_y, blur, spread| crate::ShadowLayer {
        offset_x: 0.,
        offset_y,
        blur,
        spread,
        color: [0., 0., 0., 0.1],
    };
    let elevation = |shadows| Elevation {
        ring_width: 1.,
        ring_alpha: 0.10,
        shadows,
    };
    MenuRecipe {
        elevation: elevation([shadow(4., 6., -1.), shadow(2., 4., -2.)]),
        nested_elevation: elevation([shadow(10., 15., -3.), shadow(4., 6., -4.)]),
        widths: [128, 144, 160, 176, 192, 224],
        padding: 4,
        inset: 4.,
        offset: 4.,
        radius: 8.,
        item_height: 28,
        label_height: 24,
        rule_height: 9,
        line_height: 1,
        inline_padding: 6,
        icon_size: 16,
        gap: 6,
        root: "flex flex-col items-center",
        panel: "flex flex-col",
        viewport: "flex flex-col flex-1",
        branch: "flex flex-col shrink-0",
        row: "flex items-center shrink-0",
        label: "text-xs font-medium text-muted-foreground",
        action: "text-sm",
        muted: "text-sm text-muted-foreground",
        destructive: "text-sm text-destructive",
        shortcut: "text-xs text-muted-foreground",
        rule: "flex flex-col justify-center shrink-0",
        separator: Surface {
            fill: Paint::ForegroundTint(0.10),
            radius: 0.,
            stroke: None,
        },
        highlight: Surface {
            fill: Paint::Muted,
            radius: 6.,
            stroke: None,
        },
        danger_highlight: Surface {
            fill: Paint::DestructiveTint {
                light: 0.1,
                dark: 0.2,
            },
            radius: 6.,
            stroke: None,
        },
    }
}
