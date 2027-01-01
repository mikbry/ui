//! Appearance of a pagination landmark and its link controls.
use crate::{
    button,
    element::{Paint, Surface},
};

pub struct PaginationRecipe {
    pub root: &'static str,
    pub row: &'static str,
    pub item: &'static str,
    pub responsive_label: &'static str,
    pub gap: u32,
    pub ellipsis: String,
    pub ellipsis_size: u32,
    pub ellipsis_icon: u32,
}

pub fn pagination() -> PaginationRecipe {
    let ellipsis_size = 32;
    PaginationRecipe {
        root: "flex items-center justify-center",
        row: "flex items-center shrink-0",
        item: "flex items-center shrink-0",
        responsive_label: "hidden sm:block shrink-0",
        gap: 2,
        ellipsis: format!(
            "flex items-center justify-center shrink-0 w-{}",
            ellipsis_size / 4
        ),
        ellipsis_size,
        ellipsis_icon: 16,
    }
}

pub struct LinkRecipe {
    pub class: String,
    pub label: &'static str,
    pub height: u32,
    pub width: Option<u32>,
    pub padding: u32,
    pub icon_padding: u32,
    pub gap: u32,
    pub icon: u32,
    pub surface: Surface,
    pub hover: Paint,
    pub disabled_opacity: f32,
}

pub fn link(size: &str, active: bool, adjacent: bool) -> LinkRecipe {
    // A pagination link is a merged Button: it keeps the button's values.
    let metrics = button::button(size, false);
    let variant = if active { "outline" } else { "ghost" };
    let light = button::colors(variant, false, size == "inline", false);
    let dark = button::colors(variant, true, size == "inline", false);
    let themed = |light, dark| Paint::Themed { light, dark };
    let width = metrics.square.then_some(metrics.height);
    let inner = "flex items-center justify-center shrink-0";
    LinkRecipe {
        class: width.map_or_else(
            || inner.to_string(),
            |width| format!("{inner} w-{}", width / 4),
        ),
        label: match size {
            "xs" => "text-xs font-medium",
            "inline" => "text-sm",
            _ => "text-sm font-medium",
        },
        height: metrics.height,
        width,
        padding: if width.is_some() {
            0
        } else {
            metrics.padding + metrics.border
        },
        icon_padding: if width.is_some() {
            0
        } else {
            // Previous and Next tighten only the edge with a chevron.
            metrics.icon_padding.min(6) + metrics.border
        },
        gap: if adjacent { metrics.gap } else { 0 },
        icon: metrics.icon,
        surface: Surface {
            fill: themed(light.idle.fill, dark.idle.fill),
            radius: metrics.radius_px(button::MEASURED_RADIUS),
            stroke: (active && metrics.border > 0).then_some((
                themed(light.idle.border, dark.idle.border),
                metrics.border as f32,
            )),
        },
        hover: themed(light.hover.fill, dark.hover.fill),
        disabled_opacity: button::DISABLED_OPACITY,
    }
}

pub struct PageSizeRecipe {
    pub row: &'static str,
    pub select: &'static str,
    pub field: &'static str,
}

pub fn page_size() -> PageSizeRecipe {
    PageSizeRecipe {
        row: "flex items-center justify-between gap-4 shrink-0",
        select: "w-20",
        field: "shrink-0",
    }
}
