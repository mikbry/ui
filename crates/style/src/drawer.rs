//! Base Rhea floating panel and part recipes. Sizes are logical pixels.
use crate::element::{Paint, PanelRecipe, Scrim, Surface};
use crate::{element::PanelFrame, ShadowLayer};

const fn shadow(offset_y: f32, blur: f32, spread: f32) -> ShadowLayer {
    ShadowLayer {
        offset_x: 0.,
        offset_y,
        blur,
        spread,
        color: [0., 0., 0., 0.1],
    }
}

/// Spacing of the panel's parts in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawerSpacing {
    /// Around the header, body and footer of a panel on an edge.
    pub padding: f32,
    /// Between the title and the description, below `geometry.breakpoint`
    /// and from it.
    pub title_gap: f32,
    pub wide_title_gap: f32,
    pub footer_gap: f32,
    pub handle_row: u32,
    /// A centered panel's padding and the gap between its parts.
    pub center_padding: f32,
    pub center_gap: f32,
    /// The title's line in a centered panel. Its box keeps the edge layout's
    /// line, centered on this one, where a renderer has no line height of its own.
    pub center_title_line: f32,
    pub title_line: f32,
    pub close_size: f32,
    pub close_inset: f32,
    /// The empty body of a panel on the top or bottom edge.
    pub placeholder_height: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawerRecipe {
    pub round_controls: bool,
    pub handle_surface: Surface,
    pub handle_size: (u32, u32),
    pub placeholder_surface: Surface,
    pub geometry: PanelRecipe,
    pub frame: PanelFrame,
    pub spacing: DrawerSpacing,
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
            // The largest height of a panel as high as its content. The
            // viewport less `max_vertical_gap` bounds it too.
            height: f32::INFINITY,
            center_width: 425.,
            center_margin: 16.,
            scrim: Scrim::FLOATING_PANEL,
            radius: 24.,
            stack_offset: 12.,
        },
        frame: PanelFrame {
            border: 1.,
            shadows: [shadow(20., 25., -5.), shadow(8., 10., -6.)],
            ring_width: 1.,
            ring_alpha: 0.05,
            dark_ring_alpha: 0.10,
        },
        spacing: DrawerSpacing {
            padding: 16.,
            title_gap: 2.,
            wide_title_gap: 6.,
            footer_gap: 8.,
            handle_row: 12,
            center_padding: 24.,
            center_gap: 24.,
            center_title_line: 16.,
            title_line: 24.,
            close_size: 28.,
            close_inset: 16.,
            placeholder_height: 320.,
        },
        root: "flex flex-col items-center",
        panel: "flex flex-col",
        handle_row: "flex flex-col items-center shrink-0",
        // `geometry.breakpoint` hides it, not a class.
        mobile_handle_row: "flex flex-col items-center shrink-0",
        handle: "shrink-0",
        header: "flex flex-col shrink-0",
        title: "text-base font-medium",
        description: "text-sm text-muted-foreground",
        body: "flex flex-col flex-1",
        footer: "flex flex-col shrink-0",
        placeholder: "flex-1",
    }
}
