//! Console focus, input and rendering for the shared Menubar Custom node.

use std::{
    collections::HashMap,
    io,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

use crossterm::{
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEventKind},
    style::{StyledContent, Stylize},
};
use mikui_core::{
    components::menubar,
    headless::{Menubar, MenubarFocus, MenubarKeyResult, MenubarSelection},
    input::Key,
};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use serde_json::Value;

use super::Mikui;
use crate::{
    components::{Line, Selectable},
    overlay::to_core_key,
    renderer::frame::FrameOutput,
    terminal_text::{column_width, fit_to_columns},
};

const MARGIN: usize = 4;

#[derive(Clone, Copy)]
pub(super) struct BarLayout {
    pub row: u16,
    pub left: usize,
    pub width: usize,
    dimmed: bool,
}

impl BarLayout {
    pub(super) fn new(row: u16, width: u16) -> Self {
        Self {
            row,
            left: MARGIN,
            width: usize::from(width).saturating_sub(MARGIN + 1),
            dimmed: false,
        }
    }

    // Each pane starts at the ordinary two-cell content margin. Carry its
    // absolute offset through nested splits for the popup and hit testing.
    pub(super) fn visit(self, line: &Line, visit: &mut impl FnMut(&Line, Self)) {
        match line {
            Line::ResizeRow(split) => {
                let [primary, secondary] = split.columns.map(usize::from);
                if let Some(line) = split.primary.as_deref() {
                    Self {
                        width: primary.saturating_sub(2),
                        ..self
                    }
                    .visit(line, visit);
                }
                if let Some(line) = split.secondary.as_deref() {
                    Self {
                        left: self.left + primary + 1,
                        width: secondary.saturating_sub(2),
                        ..self
                    }
                    .visit(line, visit);
                }
            }
            _ => visit(line, self),
        }
    }
}

pub(super) struct MenubarState {
    menus: Value,
    pub(super) model: Menubar,
    layout: BarLayout,
    visible: bool,
}

#[derive(Default)]
pub(super) struct Menubars(HashMap<NodeId, MenubarState>);

impl Menubars {
    pub(super) fn sync<'a>(
        &mut self,
        tree: &AppTree,
        rows: impl Iterator<Item = (u16, &'a Line)>,
        focused: Option<NodeId>,
        (width, height): (u16, u16),
    ) {
        let mut previous = std::mem::take(&mut self.0);
        for (row, line) in rows {
            let layout = BarLayout::new(row, width);
            layout.visit(line, &mut |line, mut layout| {
                let Line::Menubar { node, dimmed, .. } = *line else {
                    return;
                };
                layout.dimmed = dimmed;
                let Some(NodeKind::Custom { props, .. }) = tree.get(node).map(|node| &node.kind)
                else {
                    return;
                };
                let mut state = previous
                    .remove(&node)
                    .filter(|state| state.menus == props["menus"])
                    .unwrap_or_else(|| MenubarState {
                        menus: props["menus"].clone(),
                        model: menubar::model(props),
                        layout,
                        visible: false,
                    });
                state.layout = layout;
                // Leave room beyond the three-cell prefix and above the footer.
                state.visible = layout.width > 3 && row < height.saturating_sub(1);
                if focused != Some(node) || !state.visible {
                    state.model.close();
                }
                self.0.insert(node, state);
            });
        }
    }

    pub(super) fn needs_mouse(&self) -> bool {
        self.0
            .values()
            .any(|state| state.visible && state.model.active_menu().is_some())
    }

    pub(super) fn visible(&self, node: NodeId) -> Option<&MenubarState> {
        self.0.get(&node).filter(|state| state.visible)
    }
}

pub(super) type NavigationReceiver = Receiver<Key>;

pub(super) enum SessionInput {
    Terminal(Event),
    Navigation(Key),
}

// Only a connected controller needs periodic polling. Use the same
// absolute deadline across ignored reports and channel disconnects.
pub(super) fn read_input(
    navigation: &mut Option<NavigationReceiver>,
    deadline: Option<Instant>,
    held_press: bool,
) -> io::Result<Option<SessionInput>> {
    loop {
        let remaining = deadline.map(|at| at.saturating_duration_since(Instant::now()));
        if remaining == Some(Duration::ZERO) {
            return Ok(None);
        }
        if let Some(receiver) = navigation {
            if !event::poll(Duration::ZERO)? {
                match receiver.try_recv() {
                    Ok(key) => return Ok(Some(SessionInput::Navigation(key))),
                    Err(TryRecvError::Disconnected) => {
                        *navigation = None;
                        continue;
                    }
                    Err(TryRecvError::Empty) => {}
                }
                let tick = Duration::from_millis(16);
                if !event::poll(remaining.map_or(tick, |wait| wait.min(tick)))? {
                    continue;
                }
            }
        } else if let Some(wait) = remaining {
            if !event::poll(wait)? {
                return Ok(None);
            }
        }
        let event = event::read()?;
        // Motion and orphan releases should not repaint the legacy screen.
        // A held control still needs its release or drag report.
        if !held_press
            && matches!(event, Event::Mouse(mouse)
            if !matches!(mouse.kind, MouseEventKind::Down(_)))
        {
            continue;
        }
        return Ok(Some(SessionInput::Terminal(event)));
    }
}

impl Mikui {
    /// Run the terminal session with host-forwarded controller navigation.
    ///
    /// Send logical arrows for trigger and item movement, Enter or Space
    /// for activation, and Escape for dismissal. The host owns the device
    /// and sends discrete presses. Up and Down can reach the bar from the
    /// regular Console selection cursor. Tab leaves the bar. Keyboard input
    /// stays available.
    pub fn run_with_menubar_input(self, input: Receiver<Key>) -> io::Result<()> {
        self.run_with_output(false, Some(input))
    }

    /// Run with retained rows and the same host-forwarded keys as
    /// [`Self::run_with_menubar_input`].
    pub fn run_retained_with_menubar_input(self, input: Receiver<Key>) -> io::Result<()> {
        self.run_with_output(true, Some(input))
    }

    // A scroll window or clipped split can omit the entire row from layout.
    #[cfg(any(windows, test))]
    pub(super) fn has_menubar(&self) -> bool {
        self.core.tree().nodes().any(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == menubar::TYPE_NAME)
        })
    }

    pub(super) fn selected_menubar(&self) -> Option<NodeId> {
        match self.selectables.get(self.app.selected_index()) {
            Some(Selectable::Menubar(bar)) => Some(bar.node),
            _ => None,
        }
    }

    pub(super) fn handle_menubar_terminal_key(&mut self, event: KeyEvent) -> bool {
        let Some(bar) = self
            .selected_menubar()
            .and_then(|id| self.menubars.visible(id))
            .map(|state| &state.model)
        else {
            return false;
        };
        if event
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
        {
            return bar.open_menu().is_some();
        }
        let Some(key) = to_core_key(event.code) else {
            return bar.open_menu().is_some();
        };
        if event.kind == KeyEventKind::Repeat && (key.is_activation() || key == Key::Escape) {
            return true;
        }
        self.handle_menubar_key(
            &key,
            event.code == KeyCode::BackTab || event.modifiers.contains(KeyModifiers::SHIFT),
        )
    }

    pub(super) fn handle_navigation_key(&mut self, key: &Key) {
        if self.menubar_input_blocked() || self.handle_menubar_key(key, false) {
            return;
        }
        match key {
            Key::Up => self.move_menubar_cursor(true),
            Key::Down => self.move_menubar_cursor(false),
            _ => {}
        }
    }

    // Pointer and controller navigation must respect the same focus scopes.
    fn menubar_input_blocked(&self) -> bool {
        self.editing
            || self.toast.browsing()
            || self.open_combobox().is_some()
            || self.combobox.held_press()
            || match self.selectables.get(self.app.selected_index()) {
                Some(Selectable::ContextMenuTrigger(trigger)) => trigger.open,
                Some(Selectable::AlertDialogTrigger(trigger)) => trigger.open,
                _ => false,
            }
    }

    pub(super) fn menubar_popup_covers(&self, row: u16) -> bool {
        let Some(bar) = self
            .selected_menubar()
            .and_then(|id| self.menubars.visible(id))
        else {
            return false;
        };
        let bottom = self.app.last_terminal_size().1.saturating_sub(1);
        bar.model
            .open_menu()
            .is_some_and(|menu| popup_rows(bar, menu, bottom).any(|item| item.row == row))
    }

    pub(super) fn handle_menubar_click(&mut self, column: u16, row: u16) {
        let (width, height) = self.app.last_terminal_size();
        if self.menubar_input_blocked()
            || column >= width.saturating_sub(1)
            || row >= height.saturating_sub(1)
        {
            return;
        }
        let column = usize::from(column);
        let focused = self.selected_menubar();

        // Popups overwrite whole rows, including any other bar underneath.
        let popup = focused.and_then(|node| {
            let state = self
                .menubars
                .0
                .get_mut(&node)
                .filter(|state| state.visible)?;
            let menu = state.model.open_menu()?;
            let item = popup_rows(state, menu, height - 1).find(|item| item.row == row)?;
            Some((node, state, item))
        });
        if let Some((node, state, item)) = popup {
            let left = state.layout.left;
            if (left..left + column_width(&item.text)).contains(&column) {
                if let Some(selection) = state.model.press_item(item.selection) {
                    self.dispatch_menubar(node, selection);
                }
            }
            return;
        }

        for (index, control) in self.selectables.iter().enumerate() {
            let Selectable::Menubar(bar) = control else {
                continue;
            };
            let Some(state) = self.menubars.0.get_mut(&bar.node) else {
                continue;
            };
            if !state.visible || state.layout.row != row {
                continue;
            }
            let already_focused = focused == Some(bar.node);
            let hit =
                triggers(state, already_focused).find(|trigger| trigger.columns.contains(&column));
            if let Some(trigger) = hit {
                if state.model.press_trigger(trigger.menu) {
                    self.app.set_selected_index(index);
                    self.sync_focused_scroll_area();
                    if !already_focused {
                        // Close any previously focused bar and update hover cards.
                        self.build_layout();
                    }
                }
                return;
            }
        }
        if let Some(state) = focused.and_then(|node| self.menubars.0.get_mut(&node)) {
            state.model.close();
        }
    }

    fn dispatch_menubar(&mut self, node: NodeId, selection: MenubarSelection) {
        if let Some(action) = menubar::action(self.core.tree(), node, selection) {
            let ctx = self.core.tree_mut().fire_action(action);
            if ctx.is_dirty() {
                self.core.tree_mut().mark_dirty();
            }
            self.build_layout();
        }
    }

    fn handle_menubar_key(&mut self, key: &Key, backwards: bool) -> bool {
        let Some(node) = self.selected_menubar() else {
            return false;
        };
        let Some(state) = self.menubars.0.get_mut(&node) else {
            return false;
        };
        if !state.visible {
            return false;
        }
        match state.model.key_down(key) {
            MenubarKeyResult::Selected(selection) => self.dispatch_menubar(node, selection),
            MenubarKeyResult::Tab | MenubarKeyResult::Ignored if *key == Key::Tab => {
                self.move_menubar_cursor(backwards);
            }
            MenubarKeyResult::Handled => {}
            _ => return state.model.open_menu().is_some(),
        }
        true
    }

    fn move_menubar_cursor(&mut self, backwards: bool) {
        if backwards {
            self.app.select_prev(self.selectables.len());
        } else {
            self.app.select_next(self.selectables.len());
        }
        self.sync_focused_scroll_area();
    }
}

pub(super) fn instructions(model: &Menubar, width: usize) -> String {
    let instructions = if model.open_menu().is_some() {
        "←→ Switch menu | ↑↓ Select item | Enter Activate | Esc Close | Tab Leave"
    } else {
        "←→ Select menu | ↑↓ / Enter Open | Tab Leave | q Quit"
    };
    fit_to_columns(instructions, width.saturating_sub(1))
}

struct Trigger {
    menu: usize,
    columns: std::ops::Range<usize>,
    text: String,
}

fn triggers(state: &MenubarState, focused: bool) -> impl Iterator<Item = Trigger> {
    let model = &state.model;
    let budget = state.layout.width;
    let active = model.active_menu().filter(|_| focused);
    let open = model.open_menu();
    let labels: Vec<_> = model
        .menus()
        .iter()
        .enumerate()
        .map(|(index, menu)| {
            let label = menu.label().replace(char::is_control, " ");
            if open == Some(index) {
                format!("[v {label}]")
            } else if active == Some(index) {
                format!("[> {label}]")
            } else if menu.is_disabled() {
                format!("({label})")
            } else {
                format!("[{label}]")
            }
        })
        .collect();

    // Keep the focused trigger visible on narrow terminals.
    let mut start = 0;
    if let Some(active) = active {
        let mut required = column_width(&labels[active]);
        start = active;
        while start > 0 {
            required += column_width(&labels[start - 1]) + 1;
            if required > budget {
                break;
            }
            start -= 1;
        }
    }

    let mut left = state.layout.left;
    let end = left + budget;
    labels
        .into_iter()
        .enumerate()
        .skip(start)
        .map_while(move |(menu, label)| {
            if left >= end {
                return None;
            }
            let length = column_width(&label).min(end - left);
            let columns = left..left + length;
            left += length + 1;
            Some(Trigger {
                menu,
                columns,
                text: fit_to_columns(&label, length),
            })
        })
}

pub(super) fn render_bar(
    state: &MenubarState,
    focused: bool,
    row: u16,
    output: &mut dyn FrameOutput,
) -> io::Result<()> {
    let mut spans = Vec::new();
    for trigger in triggers(state, focused) {
        if !spans.is_empty() {
            spans.push(" ".to_owned().reset());
        }
        spans.push(styled(
            trigger.text,
            focused && state.model.active_menu() == Some(trigger.menu),
            state.layout.dimmed || state.model.menus()[trigger.menu].is_disabled(),
        ));
    }
    output.print_spans(MARGIN as u16, row, &spans)
}

struct PopupRow {
    row: u16,
    selection: MenubarSelection,
    text: String,
    focused: bool,
    disabled: bool,
}

fn popup_rows(
    state: &MenubarState,
    menu: usize,
    footer_row: u16,
) -> impl Iterator<Item = PopupRow> + '_ {
    let model = &state.model;
    let trigger_row = state.layout.row;
    let items = model.menus()[menu].items();
    let count = items.len().max(1);
    let below = usize::from(footer_row.saturating_sub(trigger_row + 1));
    let above = usize::from(trigger_row);
    let (row, capacity) = if count > below && above > below {
        (trigger_row - count.min(above) as u16, above)
    } else {
        (trigger_row + 1, below)
    };
    let visible = count.min(capacity);
    let active = match model.focus_target() {
        Some(MenubarFocus::Item(MenubarSelection { item, .. })) => Some(item),
        _ => None,
    };
    let start = (active.unwrap_or(0) + 1)
        .saturating_sub(visible)
        .min(count - visible);

    (0..visible).map(move |offset| {
        let index = start + offset;
        let item = items.get(index);
        let focused = active == Some(index);
        let text = match item {
            Some(item) => {
                let marker = if focused {
                    "> "
                } else if item.is_disabled() {
                    "- "
                } else {
                    "  "
                };
                format!("{marker}{}", item.label().replace(char::is_control, " "))
            }
            None => "  (No commands)".into(),
        };
        PopupRow {
            row: row + offset as u16,
            selection: MenubarSelection { menu, item: index },
            text,
            focused,
            disabled: item.is_none_or(|item| item.is_disabled()),
        }
    })
}

pub(super) fn render_popup(
    state: &MenubarState,
    width: usize,
    footer_row: u16,
    output: &mut impl FrameOutput,
) -> io::Result<()> {
    let Some(menu) = state.model.open_menu() else {
        return Ok(());
    };
    // Paint complete rows over the existing content in both presenters.
    let left = state.layout.left;
    let budget = width.saturating_sub(left + 1);
    for item in popup_rows(state, menu, footer_row) {
        output.print_spans(
            0,
            item.row,
            &[
                " ".repeat(left).reset(),
                styled(
                    fit_to_columns(&item.text, budget),
                    item.focused,
                    state.layout.dimmed || item.disabled,
                ),
            ],
        )?;
    }
    Ok(())
}

fn styled(text: String, focused: bool, dimmed: bool) -> StyledContent<String> {
    let styled = if focused {
        text.black().on_white().bold()
    } else {
        text.white()
    };
    if dimmed {
        styled.dim()
    } else {
        styled
    }
}

#[cfg(test)]
mod tests;
