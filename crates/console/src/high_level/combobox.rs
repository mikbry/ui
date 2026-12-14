//! Owner-loop input and terminal geometry for the shared AppTree Combobox.

use super::{
    dim_if, FrameOutput, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, Line, Mikui, NodeId,
    Selectable, TextEditState, CONTENT_START_ROW,
};
use crate::components::{sanitize_cell_text as clean, ConsoleCombobox};
use crate::terminal_text::{fit_to_columns, suffix_to_columns};
use crossterm::{
    event::{Event, MouseButton, MouseEvent, MouseEventKind},
    style::Stylize,
};
use mikui_core::components::combobox::{interact, Interaction};
use std::{io, ops::Range};

const LEFT: u16 = 4;

#[derive(Default)]
pub(super) struct Input {
    caret: Option<(NodeId, usize)>,
    pressed: Option<Hit>,
}

impl Input {
    pub(super) fn held_press(&self) -> bool {
        self.pressed.is_some()
    }

    pub(super) fn cancel_press(&mut self) {
        self.pressed = None;
    }
}

#[derive(PartialEq, Eq, Clone, Copy)]
struct Hit {
    node: NodeId,
    revision: u64,
    row: u16,
    target: Target,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Target {
    Field(usize),
    Choose(usize),
    Inert,
}

// PaneRow treats column 2 as its origin. At the root reserve the same
// margin and the final column (terminal autowrap).
pub(super) fn root_columns(columns: u16) -> u16 {
    columns.saturating_sub(3)
}

fn width(columns: u16) -> u16 {
    columns.saturating_sub(LEFT - 2).min(52)
}

// The two panes can contain fields on the same row. Resolve either a
// selected index or a pointer column against the current split geometry.
fn locate(
    line: &Line,
    left: u16,
    columns: u16,
    matches: &impl Fn(usize, &Range<u16>) -> bool,
) -> Option<(usize, Range<u16>)> {
    match line {
        Line::Combobox(index) => {
            let span = left..left + width(columns);
            (!span.is_empty() && matches(*index, &span)).then_some((*index, span))
        }
        Line::ResizeRow(row) => {
            if let Some(primary) = row.primary.as_deref() {
                if let Some(found) = locate(primary, left, row.columns[0], matches) {
                    return Some(found);
                }
            }
            locate(
                row.secondary.as_deref()?,
                left + row.columns[0] + 1,
                row.columns[1],
                matches,
            )
        }
        _ => None,
    }
}

fn popup(
    field: &ConsoleCombobox,
    row: u16,
    height: u16,
) -> (u16, &[crate::components::combobox::ResultRow]) {
    let below = height.saturating_sub(row + 2);
    let above = row;
    let desired = field.results(usize::MAX).len().max(1);
    let up = usize::from(below) < desired && above > below;
    let results = field.results(usize::from(if up { above } else { below }));
    let start = if up {
        row - results.len().max(1) as u16
    } else {
        row + 1
    };
    (start, results)
}

impl Mikui {
    #[cfg(windows)]
    pub(super) fn has_combobox(&self) -> bool {
        self.core.tree().nodes().any(|node| {
            matches!(&node.kind, mikui_runtime::NodeKind::Custom { type_name, .. }
                if type_name == mikui_core::components::combobox::TYPE_NAME)
        })
    }

    pub(super) fn combobox_visible(&self, (columns, height): (u16, u16)) -> bool {
        let rows = height.saturating_sub(CONTENT_START_ROW + 1);
        self.layout.iter().take(usize::from(rows)).any(|line| {
            locate(line, LEFT, root_columns(columns), &|i, _| {
                matches!(self.selectables.get(i), Some(Selectable::Combobox(field)) if !field.disabled)
            }).is_some()
        })
    }

    pub(super) fn open_combobox(&self) -> Option<&ConsoleCombobox> {
        match self.selectables.get(self.app.selected_index()) {
            Some(Selectable::Combobox(field)) if field.open => Some(field),
            _ => None,
        }
    }

    fn combobox_bounds(&self, (columns, height): (u16, u16)) -> Option<(u16, Range<u16>)> {
        let index = self.app.selected_index();
        let rows = height.saturating_sub(CONTENT_START_ROW + 1);
        (0..rows).zip(&self.layout).find_map(|(offset, line)| {
            let (_, span) = locate(line, LEFT, root_columns(columns), &|i, _| i == index)?;
            Some((CONTENT_START_ROW + offset, span))
        })
    }

    fn edit_state(&self, field: &ConsoleCombobox) -> TextEditState {
        let caret = self
            .combobox
            .caret
            .filter(|(id, _)| *id == field.node)
            .map_or(field.query.len(), |(_, offset)| offset);
        TextEditState::from_parts(&field.query, caret, None)
    }

    pub(super) fn activate_combobox(&mut self, node: NodeId) {
        if self
            .combobox_bounds(self.app.last_terminal_size())
            .is_some()
        {
            self.apply_combobox(node, Interaction::Open);
        }
    }

    fn apply_combobox(&mut self, node: NodeId, interaction: Interaction<'_>) {
        self.combobox.pressed = None;
        let Some((snapshot, action)) = interact(self.core.tree_mut(), node, interaction) else {
            return;
        };
        if !snapshot.model.is_open() {
            self.combobox.caret = None;
        }
        if let Some(action) = action {
            self.fire_action(action);
        }
        self.build_layout();
    }

    pub(super) fn cancel_combobox(&mut self) {
        self.combobox = Input::default();
        if let Some(field) = self.open_combobox() {
            self.apply_combobox(field.node, Interaction::Dismiss);
        }
    }

    pub(super) fn combobox_event(&mut self, event: &Event) -> bool {
        match event {
            Event::FocusLost | Event::Resize(_, _) => {
                self.cancel_combobox();
                // Other controls also need the session notification.
                return false;
            }
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                self.combobox.pressed = None;
                if let Some(field) = self.open_combobox() {
                    self.combobox_key(*key, field.node);
                } else {
                    // Host navigation and quit keys retain their normal meaning.
                    return matches!(
                        self.selectables.get(self.app.selected_index()),
                        Some(Selectable::Combobox(_))
                    ) && key.kind == KeyEventKind::Repeat
                        && matches!(key.code, KeyCode::Enter | KeyCode::Char(' '));
                }
            }
            _ => return false,
        }
        true
    }

    fn combobox_key(&mut self, key: KeyEvent, node: NodeId) {
        if !(key.modifiers - KeyModifiers::SHIFT).is_empty() {
            return;
        }
        match key.code {
            KeyCode::Esc => self.cancel_combobox(),
            KeyCode::Tab | KeyCode::BackTab => {
                self.cancel_combobox();
                if key.code == KeyCode::BackTab || key.modifiers.contains(KeyModifiers::SHIFT) {
                    self.app.select_prev(self.selectables.len());
                } else {
                    self.app.select_next(self.selectables.len());
                }
                self.sync_focused_scroll_area();
            }
            KeyCode::Up => self.apply_combobox(node, Interaction::Previous),
            KeyCode::Down => self.apply_combobox(node, Interaction::Next),
            KeyCode::Enter if key.kind == KeyEventKind::Press => {
                self.apply_combobox(node, Interaction::Confirm)
            }
            _ => {
                let Some(field) = self.open_combobox() else {
                    return;
                };
                let mut edit = self.edit_state(field);
                match key.code {
                    KeyCode::Char(c) if !c.is_control() => edit.insert_char(c),
                    KeyCode::Backspace => edit.backspace(),
                    KeyCode::Delete => edit.delete(),
                    KeyCode::Left => edit.move_left(false),
                    KeyCode::Right => edit.move_right(false),
                    KeyCode::Home => edit.move_home(false),
                    KeyCode::End => edit.move_end(false),
                    _ => return,
                }
                let changed = edit.text() != field.query;
                self.combobox.caret = Some((node, edit.caret()));
                if changed {
                    self.apply_combobox(node, Interaction::Filter(edit.text()));
                }
            }
        }
    }

    fn combobox_hit(&self, mouse: MouseEvent) -> Option<Hit> {
        // The existing menu and dialog loops own input until dismissal.
        match self.selectables.get(self.app.selected_index()) {
            Some(Selectable::ContextMenuTrigger(trigger)) if trigger.open => return None,
            Some(Selectable::AlertDialogTrigger(trigger)) if trigger.open => return None,
            _ => {}
        }
        let (columns, height) = self.app.last_terminal_size();
        if mouse.row >= height.saturating_sub(1) {
            return None;
        }
        let hit = |node, target| {
            Some(Hit {
                node,
                revision: self.core.tree().subtree_revision(node)?,
                row: mouse.row,
                target,
            })
        };
        if let Some(field) = self.open_combobox() {
            let (row, span) = self.combobox_bounds((columns, height))?;
            if !span.contains(&mouse.column) {
                return None;
            }
            if row == mouse.row {
                return hit(field.node, Target::Field(self.app.selected_index()));
            }
            let (start, results) = popup(field, row, height);
            let offset = usize::from(mouse.row.checked_sub(start)?);
            if let Some(result) = results.get(offset) {
                return hit(
                    field.node,
                    if result.disabled {
                        Target::Inert
                    } else {
                        Target::Choose(result.index)
                    },
                );
            }
            if results.is_empty() && offset == 0 {
                return hit(field.node, Target::Inert);
            }
            return None;
        }
        if self.menubar_popup_covers(mouse.row) {
            return None;
        }
        let line = self
            .layout
            .get(usize::from(mouse.row.checked_sub(CONTENT_START_ROW)?))?;
        let (i, _) = locate(line, LEFT, root_columns(columns), &|_, span| {
            span.contains(&mouse.column)
        })?;
        let Selectable::Combobox(field) = self.selectables.get(i)? else {
            return None;
        };
        if field.disabled {
            return None;
        }
        hit(field.node, Target::Field(i))
    }

    pub(super) fn combobox_mouse(&mut self, mouse: MouseEvent) -> bool {
        let owns_pointer = self.open_combobox().is_some() || self.combobox.pressed.is_some();
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.combobox.pressed = self.combobox_hit(mouse);
                if self.combobox.pressed.is_none() {
                    if !owns_pointer {
                        return false;
                    }
                    self.cancel_combobox();
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let Some(hit) = self.combobox.pressed.take() else {
                    return owns_pointer;
                };
                if self.combobox_hit(mouse) != Some(hit) {
                    return true;
                }
                match hit.target {
                    Target::Choose(index) => {
                        self.apply_combobox(hit.node, Interaction::Choose(index))
                    }
                    Target::Field(_) if self.open_combobox().is_some() => self.cancel_combobox(),
                    Target::Field(index) => {
                        self.stop_editing();
                        self.app.set_selected_index(index);
                        self.sync_focused_scroll_area();
                        self.activate_combobox(hit.node);
                    }
                    Target::Inert => {}
                }
            }
            MouseEventKind::Down(_) if owns_pointer => self.cancel_combobox(),
            _ => return owns_pointer,
        }
        true
    }

    pub(super) fn paint_combobox_field(
        &self,
        index: usize,
        row: u16,
        columns: u16,
        output: &mut dyn FrameOutput,
    ) -> io::Result<()> {
        let Some(Selectable::Combobox(field)) = self.selectables.get(index) else {
            return Ok(());
        };
        let width = usize::from(width(columns));
        if width == 0 {
            return Ok(());
        }
        let selected = self.app.selected_index() == index;
        let text = if selected && field.open {
            let edit = self.edit_state(field);
            let (before, after) = edit.text().split_at(edit.caret());
            let prefix = format!("{} [{}", clean(&field.label), clean(before));
            // Scroll the left edge so that a long query never hides its caret.
            let prefix = suffix_to_columns(&prefix, width.saturating_sub(2));
            let suffix = if field.query.is_empty() {
                &field.placeholder
            } else {
                after
            };
            if width == 1 {
                "|".to_owned()
            } else {
                format!("{prefix}|{}]", clean(suffix))
            }
        } else {
            let value = field.value.as_ref().unwrap_or(&field.placeholder);
            let state = if field.disabled { "(disabled) " } else { "" };
            clean(&format!("{state}{} [{}] v", field.label, value))
        };
        let text = fit_to_columns(&text, width);
        let styled = if field.disabled {
            text.dark_grey()
        } else if selected {
            text.white().on_blue()
        } else {
            text.white()
        };
        output.print_styled(LEFT, row, dim_if(styled, field.dimmed || field.disabled))
    }

    pub(super) fn paint_combobox(
        &self,
        output: &mut impl FrameOutput,
        size: (u16, u16),
    ) -> io::Result<bool> {
        let Some(field) = self.open_combobox() else {
            return Ok(false);
        };
        let (columns, height) = size;
        let Some((row, span)) = self.combobox_bounds(size) else {
            return Ok(false);
        };
        let width = span.len();
        let (start, results) = popup(field, row, height);
        for offset in 0..results.len().max(1) {
            let styled = if let Some(row) = results.get(offset) {
                let marker = if row.disabled {
                    "- (disabled)"
                } else if row.highlighted {
                    ">"
                } else {
                    " "
                };
                let check = if row.committed { "*" } else { " " };
                let text = fit_to_columns(&format!("{marker}{check} {}", clean(&row.label)), width);
                if row.disabled {
                    text.dark_grey().dim()
                } else if row.highlighted {
                    text.black().on_cyan()
                } else {
                    text.white()
                }
            } else {
                fit_to_columns(&clean(&field.empty_message), width).dark_grey()
            };
            // Replace the whole underlying row, including in the full repaint path.
            let padding = " ".repeat(usize::from(columns - span.end - 1));
            output.print_spans(
                0,
                start + offset as u16,
                &[
                    " ".repeat(usize::from(span.start)).reset(),
                    dim_if(styled, field.dimmed),
                    padding.reset(),
                ],
            )?;
        }
        let hint = "Type to filter | ↑↓: Move | Enter: Select | Esc: Cancel | Tab: Next";
        let hint: String = hint
            .chars()
            .take(usize::from(columns.saturating_sub(1)))
            .collect();
        output.print_footer(height.saturating_sub(1), &hint)?;
        Ok(true)
    }
}
