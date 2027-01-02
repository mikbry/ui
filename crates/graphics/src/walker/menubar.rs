use mikui_core::components::menubar;
use mikui_core::headless::{Menubar, MenubarFocus, MenubarSelection};
use mikui_core::overlay::Side;
use mikui_runtime::{AppTree, Node, NodeId, NodeKind};
use mikui_text::{FontId, TextSystem};

use crate::bridge::WgpuRenderCtx;
use crate::components::{
    emit_inset_focus_ring, label, measure_label_width, menu_rows, popover_rect, MenuRow,
};
use crate::scroll::{ScrollState, WheelDelta};
use crate::types::{rect_contains_rounded, Color, CornerRadii, Point, Quad, Rect, Scene, Size};
use crate::WgpuTheme;

use super::{text_smoothing, HitTestEntry};

const TRIGGER_PADDING: f32 = 12.0;
const POPUP_GAP: f32 = 4.0;

pub(crate) fn props(tree: &AppTree, id: NodeId) -> Option<&serde_json::Value> {
    match &tree.get(id)?.kind {
        NodeKind::Custom { type_name, props } if type_name == menubar::TYPE_NAME => Some(props),
        _ => None,
    }
}

pub(crate) struct Metrics<'a> {
    pub theme: &'a WgpuTheme,
    pub text_system: &'a dyn TextSystem,
    pub font: FontId,
}

impl Metrics<'_> {
    fn label_width(&self, label: &str) -> f32 {
        let body = self.theme.body_style();
        measure_label_width(
            self.text_system,
            self.font,
            body.font_size_px,
            body.line_height_px,
            label,
        )
    }

    fn trigger_width(&self, label: &str) -> f32 {
        (self.label_width(label) + 2.0 * TRIGGER_PADDING).max(36.0)
    }

    pub(super) fn bar_size(&self, model: &Menubar) -> Size {
        Size::new(
            model
                .menus()
                .iter()
                .map(|menu| self.trigger_width(menu.label()))
                .sum(),
            self.theme.body_style().line_height_px + 12.0,
        )
    }

    pub(crate) fn triggers(&self, model: &Menubar, bar: Rect) -> impl Iterator<Item = Rect> + '_ {
        let widths: Vec<_> = model
            .menus()
            .iter()
            .map(|menu| self.trigger_width(menu.label()))
            .collect();
        let scale = (bar.size.width / widths.iter().sum::<f32>().max(1.0)).min(1.0);
        let mut x = bar.origin.x;
        widths.into_iter().map(move |width| {
            let width = width * scale;
            let rect = Rect::new(
                Point::new(x, bar.origin.y),
                Size::new(width, bar.size.height),
            );
            x += width;
            rect
        })
    }
}

pub(super) fn render_bar(
    ctx: &mut WgpuRenderCtx<'_>,
    id: NodeId,
    rect: Rect,
    model: &Menubar,
    focus: Option<MenubarFocus>,
) {
    if model.menus().is_empty() || rect.size.width <= 0.0 || rect.size.height <= 0.0 {
        return;
    }
    let metrics = Metrics {
        theme: ctx.theme,
        text_system: ctx.text_system,
        font: ctx.slug_font_id.unwrap_or(FontId::BITMAP),
    };
    let body = ctx.theme.body_style();
    for (index, (menu, trigger)) in model
        .menus()
        .iter()
        .zip(metrics.triggers(model, rect))
        .enumerate()
    {
        let expanded = match focus {
            Some(MenubarFocus::Popup(menu) | MenubarFocus::Item(MenubarSelection { menu, .. })) => {
                menu == index
            }
            _ => false,
        };
        let radius = 4.0;
        if expanded {
            ctx.scene.quad(Quad {
                rect: trigger,
                fill: ctx.theme.tokens.accent,
                corner_radii: CornerRadii::all(radius),
                stroke: None,
            });
        }
        let color = if menu.is_disabled() {
            ctx.theme.tokens.muted_foreground.with_alpha(0.5)
        } else if expanded {
            ctx.theme.tokens.accent_foreground
        } else {
            body.color
        };
        let inset = TRIGGER_PADDING.min(trigger.size.width / 4.0);
        // Keep narrow triggers single-line even when the bar shrinks.
        ctx.scene.push_clip(trigger);
        label(
            ctx.scene,
            Rect::new(
                Point::new(
                    trigger.origin.x + inset,
                    trigger.center().y - body.line_height_px / 2.0,
                ),
                Size::new(
                    (metrics.label_width(menu.label()) + 1.0).max(trigger.size.width - 2.0 * inset),
                    body.line_height_px,
                ),
            ),
            menu.label(),
            crate::types::TextStyle { color, ..body },
        );
        ctx.scene.pop_clip();
        if focus == Some(MenubarFocus::Trigger(index)) {
            emit_inset_focus_ring(ctx.scene, trigger, radius, ctx.theme.tokens.primary_ring);
        }
    }

    // One retained hit lets the walker apply its usual viewport and scroll
    // clipping. The owner resolves the trigger index with the same metrics.
    ctx.hits.push(HitTestEntry {
        node: id,
        rect,
        action: None,
        disabled: true,
        corner_radii: CornerRadii::all(0.0),
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform: None,
    });
}

pub(crate) struct Popup {
    pub node: NodeId,
    pub menu: usize,
    pub rect: Rect,
    radii: CornerRadii,
    pub first: usize,
    pub count: usize,
    pub rows: Rect,
    row_height: f32,
    // Preserve fractional trackpad input separately from the painted row.
    scroll: ScrollState,
    /// The place in the scene where its paint starts.
    #[allow(dead_code)] // Read where an accessibility host is compiled.
    pub at: usize,
}

#[cfg(test)]
impl Popup {
    pub(crate) fn measure(&self) -> Vec<(String, Rect)> {
        [
            ("popup".to_owned(), self.rect),
            ("popup rows".to_owned(), self.rows),
        ]
        .into_iter()
        .chain((0..self.count).map(|row| {
            let mut rect = self.rows;
            rect.origin.y += row as f32 * self.row_height;
            rect.size.height = self.row_height;
            (format!("popup row {row}"), rect)
        }))
        .collect()
    }
}

impl Popup {
    pub fn wheel(&mut self, delta: WheelDelta) -> std::ops::Range<usize> {
        self.scroll.apply_wheel(delta, self.row_height);
        let first = (self.scroll.offset() / self.row_height).round() as usize;
        first..first + self.count
    }

    pub fn reveal(&mut self, focus: MenubarFocus) -> bool {
        let MenubarFocus::Item(selection) = focus else {
            return false;
        };
        if selection.menu != self.menu
            || (self.first..self.first + self.count).contains(&selection.item)
        {
            return false;
        }
        self.scroll
            .ensure_visible(selection.item as f32 * self.row_height, self.row_height);
        true
    }

    pub fn blocker(&self) -> HitTestEntry {
        HitTestEntry {
            node: self.node,
            rect: self.rect,
            action: None,
            disabled: true,
            corner_radii: self.radii,
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }
    }

    pub fn contains(&self, point: Point) -> bool {
        rect_contains_rounded(self.rect, self.radii, point)
    }

    #[cfg(any(
        all(target_os = "macos", feature = "appkit-host"),
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility"),
        all(test, not(target_arch = "wasm32"))
    ))]
    pub(crate) fn row_rect(&self, row: usize) -> Rect {
        let mut rect = self.rows;
        rect.origin.y += row as f32 * self.row_height;
        rect.size.height = self.row_height;
        rect
    }

    pub fn item_at(&self, point: Point) -> Option<MenubarSelection> {
        if !self.contains(point) || !crate::types::rect_contains(self.rows, point) {
            return None;
        }
        let row = ((point.y - self.rows.origin.y) / self.row_height) as usize;
        (row < self.count).then_some(MenubarSelection {
            menu: self.menu,
            item: self.first + row,
        })
    }
}

#[allow(clippy::too_many_arguments)] // One popup's paint.
pub(crate) fn render_popup(
    scene: &mut Scene,
    metrics: &Metrics<'_>,
    node: NodeId,
    model: &Menubar,
    anchor: Rect,
    previous: Option<&Popup>,
    backdrop: Color,
    part: Option<&Node>,
) -> Option<Popup> {
    let menu = model.open_menu()?;
    render_commands(
        scene,
        metrics,
        node,
        Commands::Bar(model, menu, anchor),
        previous,
        backdrop,
        part,
    )
}

pub(crate) enum Commands<'a> {
    Bar(&'a Menubar, usize, Rect),
    Context(&'a mikui_core::headless::MenuList, Point),
}

/// Shared panel, clipping, row geometry and scroll window for both menu hosts.
#[allow(clippy::too_many_arguments)] // One popup's paint.
pub(crate) fn render_commands(
    scene: &mut Scene,
    metrics: &Metrics<'_>,
    node: NodeId,
    commands: Commands<'_>,
    previous: Option<&Popup>,
    backdrop: Color,
    part: Option<&Node>,
) -> Option<Popup> {
    let (items, menu, focus, anchor) = match commands {
        Commands::Bar(model, menu, anchor) => (
            model.menus()[menu].items(),
            menu,
            model.focus_target(),
            anchor,
        ),
        Commands::Context(list, point) => {
            let focus = list
                .selected_index()
                .map_or(MenubarFocus::Popup(0), |item| {
                    MenubarFocus::Item(MenubarSelection { menu: 0, item })
                });
            (
                list.items(),
                0,
                Some(focus),
                Rect::new(point, Size::new(0., 0.)),
            )
        }
    };
    let panel = metrics.theme.panel_compact();
    let row_height = metrics.theme.body_style().line_height_px + 8.0;
    let padding = panel.padding;
    let vertical_padding = padding.top + padding.bottom;
    let viewport = scene.viewport;
    // Never leave a keyboard-selectable command behind a wholly clipped row.
    if viewport.height < row_height + vertical_padding
        || viewport.width <= padding.left + padding.right + 20.0
    {
        return None;
    }
    let width = items
        .iter()
        .map(|item| metrics.label_width(item.label()) + 20.0)
        .fold(anchor.size.width.max(120.0), f32::max)
        + padding.left
        + padding.right;
    // Keep at least one row when there is very little room. Keyboard movement
    // adjusts the visible range as needed when a menu is taller than the window.
    let available = match commands {
        Commands::Bar(..) => {
            (viewport.height - anchor.height_end()).max(anchor.origin.y) - POPUP_GAP
        }
        Commands::Context(..) => viewport.height,
    };
    let capacity = ((available - vertical_padding) / row_height)
        .floor()
        .max(1.0) as usize;
    let count = items.len().min(capacity);
    let previous = previous.filter(|popup| popup.node == node && popup.menu == menu);
    let mut scroll = previous.map_or_else(ScrollState::default, |popup| popup.scroll);
    scroll.set_extent(items.len() as f32 * row_height, count as f32 * row_height);

    // Reveal on open or resize. Repeating this on every repaint would undo
    // wheel movement through a range containing only disabled commands.
    if previous.is_none_or(|popup| popup.count != count || popup.row_height != row_height) {
        if let Some(MenubarFocus::Item(selection)) = focus {
            scroll.ensure_visible(selection.item as f32 * row_height, row_height);
        }
    }
    let first = ((scroll.offset() / row_height).round() as usize).min(items.len() - count);
    let size = Size::new(
        width.min(viewport.width),
        (count.max(1) as f32 * row_height + vertical_padding).min(viewport.height),
    );
    let rect = match commands {
        Commands::Context(_, point) => {
            use mikui_core::geometry as geo;
            crate::input_router::from_core_rect(mikui_core::components::context_menu::popup_rect(
                geo::Point::new(point.x, point.y),
                geo::Size::new(size.width, size.height),
                geo::Size::new(viewport.width, viewport.height),
                2.,
            ))
        }
        Commands::Bar(..) => popover_rect(
            Rect::new(anchor.origin, Size::new(size.width, anchor.size.height)),
            size,
            Side::Bottom,
            POPUP_GAP,
            viewport,
        ),
    };
    let radii = CornerRadii::all(panel.corner_radius);
    let rows: Vec<_> = items[first..first + count]
        .iter()
        .enumerate()
        .map(|(index, item)| MenuRow {
            label: item.label(),
            disabled: item.is_disabled(),
            highlighted: focus
                == Some(MenubarFocus::Item(MenubarSelection {
                    menu,
                    item: first + index,
                })),
            committed: false,
        })
        .collect();
    let at = scene.primitives.len();
    let part = text_smoothing::open(scene, part);
    scene.push_clip(rect);
    let from = scene.primitives.len();
    let rows = menu_rows(scene, rect, None, &rows, metrics.theme);
    // #1240: only `WgpuApp` paints these popups, after the walk; its own
    // `Linear` blend over its walk root `backdrop` (see the helper).
    crate::theme::resolve_border_tokens_native(scene, from, metrics.theme, backdrop);
    if focus == Some(MenubarFocus::Popup(menu)) {
        emit_inset_focus_ring(
            scene,
            rect,
            panel.corner_radius,
            metrics.theme.tokens.primary_ring,
        );
    }
    scene.pop_clip();
    text_smoothing::close(scene, part);
    Some(Popup {
        node,
        menu,
        rect,
        radii,
        first,
        count,
        rows,
        row_height,
        scroll,
        at,
    })
}
