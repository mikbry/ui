//! Appearance of a navigation landmark and its anchored link groups.
use crate::{
    element::{Elevation, Paint, Surface},
    ShadowLayer,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NavigationPanel {
    #[default]
    List,
    Grid,
    Compact,
}

pub struct NavigationRecipe {
    pub list: &'static str,
    pub item: &'static str,
    pub wide_item: &'static str,
    pub control: &'static str,
    pub label: &'static str,
    pub disabled_label: &'static str,
    pub height: u32,
    pub inset: u32,
    pub indicator: &'static str,
    pub indicator_gap: u32,
    pub indicator_size: u32,
    pub trigger: Surface,
    pub highlight: Paint,
    pub active: Paint,
    pub panel: &'static str,
    pub viewport: &'static str,
    pub column: &'static str,
    pub row: &'static str,
    pub width: f32,
    pub wider: Option<(f32, f32)>,
    pub offset: f32,
    pub margin: f32,
    pub elevation: Elevation,
    pub padding: u32,
    pub grid_gap: u32,
    pub link: Surface,
    pub link_padding: u32,
    pub icon_size: u32,
    pub icon_gap: u32,
    pub plain: &'static str,
    pub grid_row: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub title_gap: u32,
    pub max_lines: std::num::NonZeroU16,
    pub title_leading: f32,
    pub description_leading: f32,
}

pub fn navigation_menu(panel: NavigationPanel) -> NavigationRecipe {
    let (width, wider, grid_gap) = match panel {
        NavigationPanel::List => (392., None, 0),
        NavigationPanel::Grid => (508., Some((1024., 608.)), 8),
        NavigationPanel::Compact => (208., None, 0),
    };
    let surface = |radius| Surface {
        fill: Paint::ForegroundTint(0.),
        radius,
        stroke: None,
    };
    let shadow = |offset_y, blur, spread| ShadowLayer {
        offset_x: 0.,
        offset_y,
        blur,
        spread,
        color: [0., 0., 0., 0.1],
    };
    NavigationRecipe {
        list: "flex items-center justify-center shrink-0",
        item: "shrink-0",
        wide_item: "hidden md:block shrink-0",
        control: "flex items-center justify-center shrink-0",
        label: "text-sm font-medium",
        disabled_label: "text-sm font-medium text-muted-foreground",
        height: 36,
        inset: 10,
        indicator: "flex items-center shrink-0",
        indicator_gap: 4,
        indicator_size: 12,
        trigger: surface(10.),
        highlight: Paint::Muted,
        active: Paint::MutedTint(0.5),
        panel: "flex flex-col",
        viewport: "flex flex-col flex-1",
        column: "flex flex-col shrink-0",
        row: "flex items-center shrink-0",
        width,
        wider,
        grid_gap,
        offset: 8.,
        margin: 5.,
        padding: 4,
        elevation: Elevation {
            ring_width: 1.,
            ring_alpha: 0.1,
            shadows: [shadow(1., 3., 0.), shadow(1., 2., -1.)],
        },
        link: surface(8.),
        link_padding: 8,
        icon_size: 16,
        icon_gap: 8,
        plain: "text-sm",
        grid_row: "flex shrink-0",
        title: "text-sm font-medium",
        description: "text-sm text-muted-foreground",
        title_gap: 4,
        max_lines: std::num::NonZeroU16::new(2).unwrap(),
        title_leading: 1.,
        description_leading: 20. / 14.,
    }
}
