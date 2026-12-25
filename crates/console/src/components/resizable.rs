//! Two retained Console panes with a keyboard-operated separator.

use super::{
    remap_lines, walk_children, windowed_areas, Line, Paging, RowStyle, ScrollStats, Selectable,
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use mikui_core::components::{Button, Component, LowerToTree, LoweringRegistry};
use mikui_core::headless::{PanelLimits, Resizable, ResizableOrientation};
use mikui_core::origin::Origin;
use mikui_runtime::{AppTree, ClassParseError, Node, NodeId, NodeKind};
use serde_json::{json, Value};

pub(crate) const TYPE_NAME: &str = "console_resizable";

/// A two-pane split for the Console backend. Both children are lowered once
/// and keep their tree identities as the divider or terminal size changes.
///
/// `rows` is the preferred height, including the divider row for a vertical
/// split. The available viewport can reduce that height. Overflow is clipped
/// to the pane's cells. An empty pane is valid.
pub struct ConsoleResizable {
    model: Resizable,
    rows: u16,
    retired: mikui_runtime::tree::Retired,
    panes: [Option<Box<dyn Component>>; 2],
    on_resize: Option<Box<dyn Fn()>>,
    origin: Origin,
}

impl ConsoleResizable {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(
        model: Resizable,
        rows: u16,
        primary: impl Component + 'static,
        secondary: impl Component + 'static,
    ) -> Self {
        Self {
            origin: Origin::caller(),
            model,
            rows: rows.max(if model.orientation() == ResizableOrientation::Vertical {
                2
            } else {
                1
            }),
            retired: Default::default(),
            panes: [Some(Box::new(primary)), Some(Box::new(secondary))],
            on_resize: None,
        }
    }

    /// Run once after a keyboard resize changes the model. Viewport
    /// reflow, focus changes and keys clamped to an endpoint are silent.
    pub fn on_resize(mut self, callback: impl Fn() + 'static) -> Self {
        self.on_resize = Some(Box::new(callback));
        self
    }

    /// Read the current percentage shares from a lowered split.
    pub fn sizes(tree: &AppTree, node: NodeId) -> Option<[f64; 2]> {
        Some(read_model(split_props(tree.get(node)?)?)?.sizes())
    }
}

impl Component for ConsoleResizable {}

impl LowerToTree for ConsoleResizable {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let limits = self.model.limits();
        let props = json!({
            "vertical": self.model.orientation() == ResizableOrientation::Vertical,
            "min": limits.min,
            "max": limits.max,
            "primary": self.model.sizes()[0],
            "rows": self.rows,
        });
        // A later failure must also undo actions owned by custom controls,
        // which cannot be recovered by removing just the Button nodes.
        self.retired.edit(tree, |tree| {
            let id = tree.push_custom(parent, TYPE_NAME, props, "")?;
            for pane in &mut self.panes {
                let slot = tree.push_view(id, "")?;
                if let Some(content) = pane.as_deref_mut() {
                    registry.lower(content, tree, slot)?;
                    tree.retire(pane.take());
                }
            }
            if let Some(callback) = self.on_resize.take() {
                // A Button owns its action for the lifetime of the tree node.
                Button::new("")
                    .class("hidden")
                    .on_press(callback)
                    .lower_to_tree(tree, id, registry)?;
            }
            Ok(id)
        })
    }
}

fn split_props(node: &Node) -> Option<&Value> {
    match &node.kind {
        NodeKind::Custom { type_name, props } if type_name == TYPE_NAME => Some(props),
        _ => None,
    }
}

fn read_model(props: &Value) -> Option<Resizable> {
    let orientation = if props["vertical"].as_bool()? {
        ResizableOrientation::Vertical
    } else {
        ResizableOrientation::Horizontal
    };
    Resizable::new(
        orientation,
        props["primary"].as_f64()?,
        PanelLimits {
            min: props["min"].as_f64()?,
            max: props["max"].as_f64()?,
        },
        PanelLimits::default(),
    )
    .ok()
}

#[derive(Clone, Debug)]
pub struct ConsoleResizeHandle {
    pub(crate) node: NodeId,
    pub(crate) scroll_area: Option<NodeId>,
    pub(crate) orientation: ResizableOrientation,
}

pub(crate) enum ResizeKey {
    Ignored,
    Consumed,
    Changed,
}

pub(crate) fn resize_key(tree: &mut AppTree, node: NodeId, key: KeyEvent) -> ResizeKey {
    if !key.modifiers.is_empty() || key.kind == KeyEventKind::Release {
        return ResizeKey::Ignored;
    }
    let name = match key.code {
        KeyCode::Left => "ArrowLeft",
        KeyCode::Right => "ArrowRight",
        KeyCode::Up => "ArrowUp",
        KeyCode::Down => "ArrowDown",
        KeyCode::Home => "Home",
        KeyCode::End => "End",
        _ => return ResizeKey::Ignored,
    };
    let Some(node_data) = tree.get(node) else {
        return ResizeKey::Ignored;
    };
    let Some(props) = split_props(node_data) else {
        return ResizeKey::Ignored;
    };
    let Some(mut model) = read_model(props) else {
        return ResizeKey::Ignored;
    };
    if !model.resize_key(name) {
        return ResizeKey::Ignored;
    }
    if props["primary"].as_f64() == Some(model.sizes()[0]) {
        return ResizeKey::Consumed;
    }
    let action = node_data
        .children
        .get(2)
        .and_then(|id| match &tree.get(*id)?.kind {
            NodeKind::Button(button) => button.on_press,
            _ => None,
        });
    let mut props = props.clone();
    props["primary"] = json!(model.sizes()[0]);
    tree.set_custom_props(node, &props);
    if let Some(action) = action {
        let ctx = tree.fire_action(action);
        if ctx.is_dirty() {
            tree.mark_dirty();
        }
    }
    ResizeKey::Changed
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResizeRow {
    pub(crate) primary: Option<Box<Line>>,
    pub(crate) secondary: Option<Box<Line>>,
    pub(crate) columns: [u16; 2],
    pub(crate) divider: Option<(usize, bool)>,
}

impl ResizeRow {
    pub(super) fn has_divider(&self, index: usize) -> bool {
        self.divider.is_some_and(|(own, _)| own == index)
            || self
                .primary
                .as_deref()
                .is_some_and(|line| line.has_divider(index))
            || self
                .secondary
                .as_deref()
                .is_some_and(|line| line.has_divider(index))
    }

    pub(super) fn remap(&mut self, remap: &mut impl FnMut(usize) -> usize) {
        if let Some(primary) = &mut self.primary {
            primary.remap_indices(remap);
        }
        if let Some((index, _)) = &mut self.divider {
            *index = remap(*index);
        }
        if let Some(secondary) = &mut self.secondary {
            secondary.remap_indices(remap);
        }
    }
}

#[allow(clippy::too_many_arguments)] // Walk state, as in `walk_children`.
pub(super) fn push_rows(
    tree: &AppTree,
    node: &Node,
    layout: &mut Vec<Line>,
    selectables: &mut Vec<Selectable>,
    paging: Paging,
    area: Option<NodeId>,
    size: (usize, usize),
    stats: &mut ScrollStats,
    style: RowStyle,
) {
    let Some(props) = split_props(node) else {
        return;
    };
    let Some(model) = read_model(props) else {
        return;
    };
    let Some(slots) = node.children.get(..2) else {
        return;
    };
    let (columns, available_rows) = size;
    let columns = u16::try_from(columns).unwrap_or(80);
    let preferred = props["rows"]
        .as_u64()
        .and_then(|rows| u16::try_from(rows).ok())
        .unwrap_or(1);
    let rows = preferred.min(u16::try_from(available_rows).unwrap_or(u16::MAX));
    let vertical = model.orientation() == ResizableOrientation::Vertical;
    if columns == 0 || rows == 0 || (vertical && rows < 2) || (!vertical && columns < 2) {
        return;
    }

    let available = if vertical { rows - 1 } else { columns - 1 };
    let primary = (f64::from(available) * model.sizes()[0] / 100.0).round() as u16;
    let secondary = available - primary;
    let extents = if vertical {
        [(columns, primary), (columns, secondary)]
    } else {
        [(primary, rows), (secondary, rows)]
    };

    let mut panes = [Vec::new(), Vec::new()];
    let mut divider = 0;
    for (i, (&slot, (width, height))) in slots.iter().zip(extents).enumerate() {
        if width > 0 && height > 0 {
            let mut scoped = Vec::new();
            let measure = || ScrollStats {
                term_width: usize::from(width),
                split_rows: usize::from(height),
                ..ScrollStats::default()
            };
            let mut pane = measure();
            // Windowed areas share the lines that the rest of the pane,
            // their indicators included, leaves free.
            let areas = windowed_areas(tree, slot);
            if areas > 0 {
                let mut lines = Vec::new();
                walk_children(
                    tree,
                    &[slot],
                    &mut lines,
                    &mut Vec::new(),
                    paging,
                    None,
                    &mut measure(),
                    style,
                );
                pane.pane_rows = usize::from(height)
                    .saturating_sub(lines.len())
                    .checked_div(areas)
                    .map_or(0, |rows| rows.max(1));
            }
            walk_children(
                tree,
                &[slot],
                &mut panes[i],
                &mut scoped,
                paging,
                area.map(|id| (id, usize::MAX)),
                &mut pane,
                style,
            );
            // Windowed areas in a pane page like any other nested area.
            stats.max_total_pages = stats.max_total_pages.max(pane.max_total_pages);
            stats
                .total_pages_per_area
                .append(&mut pane.total_pages_per_area);
            stats.nested_page_rows.append(&mut pane.nested_page_rows);
            panes[i].truncate(usize::from(height));
            remap_lines(&mut panes[i], &scoped, selectables);
        }
        if i == 0 {
            divider = selectables.len();
            selectables.push(Selectable::ResizeHandle(ConsoleResizeHandle {
                node: node.id,
                scroll_area: area,
                orientation: model.orientation(),
            }));
        }
    }
    let [first, second] = panes;
    let mut first = first.into_iter();
    let mut second = second.into_iter();
    for row in 0..rows {
        let mut line = ResizeRow {
            primary: None,
            secondary: None,
            columns: [columns, 0],
            divider: None,
        };
        if !vertical {
            line.primary = first.next().map(Box::new);
            line.secondary = second.next().map(Box::new);
            line.columns = [primary, secondary];
            line.divider = Some((divider, false));
        } else if row == primary {
            line.divider = Some((divider, true));
        } else {
            let pane = if row < primary {
                &mut first
            } else {
                &mut second
            };
            line.primary = pane.next().map(Box::new);
        }
        layout.push(Line::ResizeRow(line));
    }
}
