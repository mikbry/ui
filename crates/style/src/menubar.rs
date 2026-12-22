//! Horizontal menu bar and its anchored menu recipe.

use crate::{
    dropdown_menu::{menu, MenuRecipe},
    element::{Paint, Surface},
};

pub struct MenubarRecipe {
    pub root: &'static str,
    pub trigger: &'static str,
    pub label: &'static str,
    pub disabled_label: &'static str,
    pub surface: Surface,
    pub trigger_surface: Surface,
    pub trigger_highlight: Paint,
    pub height: u32,
    pub padding: u32,
    pub gap: u32,
    pub max_width: u32,
    pub trigger_height: u32,
    pub trigger_inset: u32,
    pub row_padding: u32,
    pub align_offset: f32,
    pub min_width: f32,
    pub sub_min_width: f32,
    pub sub_gap: f32,
    pub sub_align_offset: f32,
    pub menu: MenuRecipe,
}

pub fn menubar() -> MenubarRecipe {
    let mut menu = menu();
    menu.widths[0] = 384;
    menu.widths[5] = 256;
    menu.offset = 8.;
    menu.separator.fill = Paint::Border;
    menu.label = "text-sm font-medium";
    menu.shortcut = "text-xs text-muted-foreground";
    MenubarRecipe {
        root: "flex items-center",
        trigger: "flex items-center justify-center shrink-0",
        label: "text-sm font-medium",
        disabled_label: "text-sm font-medium text-muted-foreground",
        surface: Surface {
            fill: Paint::ForegroundTint(0.),
            radius: 8.,
            stroke: Some((Paint::Border, 1.)),
        },
        trigger_surface: Surface {
            fill: Paint::ForegroundTint(0.),
            radius: 4.,
            stroke: None,
        },
        trigger_highlight: Paint::Muted,
        height: 32,
        padding: 4,
        gap: 2,
        max_width: 288,
        trigger_height: 24,
        trigger_inset: 6,
        row_padding: 4,
        align_offset: -4.,
        min_width: 144.,
        sub_min_width: 128.,
        sub_gap: 0.,
        sub_align_offset: -3.,
        menu,
    }
}
