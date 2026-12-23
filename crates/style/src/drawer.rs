//! Base Rhea floating panel and part recipes. Sizes are logical pixels.
use crate::element::{Paint, PanelRecipe, Scrim, Surface};
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawerRecipe {
    pub round_controls: bool,
    pub handle_surface: Surface,
    pub handle_size: (u32, u32),
    pub placeholder_surface: Surface,
    pub geometry: PanelRecipe,
    pub root: &'static str,
    pub panel: &'static str,
    pub handle_row: &'static str,
    pub mobile_handle_row: &'static str,
    pub handle: &'static str,
    pub header: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub body: &'static str,
    pub footer: &'static str,
    pub placeholder: &'static str,
}
pub fn drawer() -> DrawerRecipe {
    DrawerRecipe {
        round_controls: true,
        handle_size: (100, 6),
        handle_surface: Surface {
            fill: Paint::Muted,
            radius: 3.,
            stroke: None,
        },
        placeholder_surface: Surface {
            fill: Paint::Muted,
            radius: 16.,
            stroke: None,
        },
        geometry: PanelRecipe {
            inset: 8.,
            breakpoint: 768.,
            side_breakpoint: 640.,
            side_width: 384.,
            narrow_side_fraction: 0.75,
            max_vertical_gap: 96.,
            height: 630.,
            center_width: 425.,
            center_margin: 16.,
            scrim: Scrim::FLOATING_PANEL,
            radius: 24.,
            stack_offset: 12.,
        },
        root: "flex flex-col items-center",
        panel: "flex flex-col gap-4 p-4",
        handle_row: "flex flex-col items-center shrink-0",
        mobile_handle_row: "flex flex-col items-center shrink-0 md:hidden",
        handle: "shrink-0",
        header: "flex flex-col gap-1 shrink-0",
        title: "text-base font-medium text-center md:text-left",
        description: "text-sm text-muted-foreground text-center md:text-left",
        body: "flex flex-col flex-1 gap-4",
        footer: "flex flex-col gap-2 shrink-0",
        placeholder: "flex-1",
    }
}
