use super::{Snapshot, WgpuApp};
use crate::components::{menu_rows, popover_rect, scrollbar, MenuRow};
use crate::types::{rect_contains, CornerRadii, Point, Rect, Size};
use crate::walker::{text_smoothing, HitTestEntry};
use mikui_core::overlay::Side;
use mikui_runtime::{AppTree, NodeId};
use std::sync::Weak;

const MAX_ROWS: usize = 6;
const GAP: f32 = 4.0;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Row {
    pub index: usize,
    rect: Rect,
}

pub(in crate::app) struct Press {
    row: Option<Row>,
    tree: Weak<()>,
    editor: NodeId,
    revision: u64,
}

/// A row, and the state of the options it belongs to.
#[cfg(native_shell)]
#[derive(Clone, Copy, PartialEq)]
pub(in crate::app) struct PopupRow {
    row: Row,
    editor: NodeId,
    revision: u64,
}

pub(super) struct Popup {
    pub editor: NodeId,
    pub rect: Rect,
    pub row_height: f32,
    rows: Vec<Row>,
    /// Every painted row, disabled ones too, with its option. `None` is the
    /// empty message.
    pub painted: Vec<(Option<usize>, Rect)>,
    /// The place in the scene where its paint starts.
    #[allow(dead_code)] // Read where an accessibility host is compiled.
    pub at: usize,
    owner: NodeId,
    tree: Weak<()>,
    revision: u64,
}

#[cfg(test)]
impl Popup {
    pub(in crate::app) fn measure(&self) -> Vec<(String, Rect)> {
        std::iter::once(("popup".to_owned(), self.rect))
            .chain(
                self.rows
                    .iter()
                    .enumerate()
                    .map(|(i, row)| (format!("popup row {i}"), row.rect)),
            )
            .collect()
    }
}

impl Popup {
    pub fn row_at(&self, point: Point) -> Option<Row> {
        self.rows
            .iter()
            .copied()
            .find(|row| rect_contains(row.rect, point))
    }

    #[cfg(native_shell)]
    pub fn identified_row(&self, point: Point) -> Option<PopupRow> {
        self.row_at(point).map(|row| PopupRow {
            row,
            editor: self.editor,
            revision: self.revision,
        })
    }

    pub fn press(&self, point: Point) -> Press {
        Press {
            row: self.row_at(point),
            tree: self.tree.clone(),
            editor: self.editor,
            revision: self.revision,
        }
    }

    pub fn release(&self, tree: &AppTree, press: Press, point: Point) -> Option<usize> {
        let row = press.row?;
        (press.editor == self.editor
            && press.tree.ptr_eq(&tree.identity())
            && press.revision == self.revision
            && tree.subtree_revision(self.owner) == Some(self.revision)
            && self.row_at(point) == Some(row))
        .then_some(row.index)
    }

    pub fn paint(
        app: &mut WgpuApp,
        tree: &AppTree,
        editor: NodeId,
        anchor: Rect,
        state: &Snapshot,
        reveal: bool,
    ) -> Option<Self> {
        let model = &state.model;
        let owner = tree.get(editor)?.parent?;
        let revision = tree.subtree_revision(owner)?;
        let viewport = app.scene.viewport;
        let theme = &app.theme;
        let row_height = crate::components::menu_row_height(theme);
        let padding = theme.panel_compact().padding;
        let available = anchor.origin.y.max(viewport.height - anchor.height_end())
            - GAP
            - padding.top
            - padding.bottom;
        let visible: Vec<_> = (0..model.len())
            .filter(|&i| model.is_item_visible(i))
            .collect();
        let capacity = ((available / row_height).floor() as usize).min(MAX_ROWS);
        let count = capacity.min(visible.len().max(1));
        let height = padding.top + padding.bottom + row_height * count as f32;
        if count == 0
            || anchor.size.height <= 0.0
            || anchor.size.width <= padding.left + padding.right
        {
            return None;
        }
        let rect = popover_rect(
            anchor,
            Size::new(anchor.size.width, height),
            Side::Bottom,
            GAP,
            viewport,
        );
        let mut popup = Self {
            editor,
            owner,
            tree: tree.identity(),
            revision,
            row_height,
            rect,
            rows: Vec::with_capacity(count),
            painted: Vec::with_capacity(count),
            // Set when it is painted, below.
            at: 0,
        };
        // #1240: `WgpuApp`-only, after the walk; its own `Linear` blend over
        // its walk root backdrop.
        let backdrop = app.chrome_backdrop();
        let highlight = visible
            .iter()
            .position(|&i| model.is_selected(i) && !model.is_item_disabled(i));
        // A run of the view can move the highlight too.
        let moved = highlight.is_some() && highlight != app.comboboxes.highlight;
        app.comboboxes.highlight = highlight;
        let scroll = &mut app.comboboxes.scroll;
        let extent = row_height * count as f32;
        let resized = scroll.viewport_len() != extent;
        scroll.set_extent(visible.len() as f32 * row_height, extent);
        if reveal || resized || moved {
            if let Some(position) = highlight {
                scroll.ensure_visible(position as f32 * row_height, row_height);
            } else {
                scroll.scroll_to_start();
            }
        }
        // Keep fractional trackpad progress, but expose only whole rows.
        let first = (scroll.offset() / row_height).round() as usize;
        let content = rect.inset(padding);
        let mut rows = Vec::with_capacity(count);
        for (slot, &index) in visible.iter().skip(first).take(count).enumerate() {
            let disabled = model.is_item_disabled(index);
            let row = Rect::new(
                Point::new(
                    content.origin.x,
                    content.origin.y + slot as f32 * row_height,
                ),
                Size::new(content.size.width, row_height),
            );
            popup.painted.push((Some(index), row));
            if !disabled {
                popup.rows.push(Row { index, rect: row });
            }
            rows.push(MenuRow {
                label: model.items()[index].label(),
                disabled,
                highlighted: model.is_selected(index),
                committed: model.is_value(index),
            });
        }
        if visible.is_empty() {
            let row = Rect::new(content.origin, Size::new(content.size.width, row_height));
            popup.painted.push((None, row));
            rows.push(MenuRow {
                label: &state.empty_message,
                disabled: true,
                highlighted: false,
                committed: false,
            });
        }
        popup.at = app.scene.primitives.len();
        let part = text_smoothing::open(&mut app.scene, tree.get(owner));
        app.scene.push_clip(rect);
        let from = app.scene.primitives.len();
        menu_rows(&mut app.scene, rect, None, &rows, theme);
        crate::theme::resolve_border_tokens_native(&mut app.scene, from, theme, backdrop);
        if scroll.is_scrollable() {
            let track = Rect::new(
                Point::new(rect.width_end() - 7., content.origin.y),
                Size::new(4., extent),
            );
            let thumb_len = scroll.thumb_len(extent, 12.);
            let thumb = Rect::new(
                Point::new(
                    track.origin.x,
                    track.origin.y + scroll.thumb_pos(extent, thumb_len),
                ),
                Size::new(track.size.width, thumb_len),
            );
            scrollbar(&mut app.scene, track, thumb, &theme.scrollbar());
        }
        app.scene.pop_clip();
        text_smoothing::close(&mut app.scene, part);
        // Cover underlying controls even on padding, disabled rows and empty results.
        // Selection is resolved by the original index, never a positional ActionId.
        app.hit_tests.push(HitTestEntry {
            node: owner,
            rect,
            action: None,
            disabled: true,
            corner_radii: CornerRadii::all(0.),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        });
        Some(popup)
    }
}
