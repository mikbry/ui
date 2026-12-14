//! Console focus, input and rendering for the shared Menubar Custom node.

use std::{
    collections::HashMap,
    io,
    sync::mpsc::{Receiver, TryRecvError},
    time::Duration,
};

use crossterm::{
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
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
    components::{display_width, fit_to_width, Line, Selectable},
    overlay::to_core_key,
    renderer::frame::FrameOutput,
};

const MARGIN: usize = 4;

struct MenubarState {
    menus: Value,
    model: Menubar,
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
        size: (u16, u16),
    ) {
        let mut previous = std::mem::take(&mut self.0);
        for (row, line) in rows {
            let Line::Menubar { node, .. } = line else {
                continue;
            };
            let Some(NodeKind::Custom { props, .. }) = tree.get(*node).map(|node| &node.kind)
            else {
                continue;
            };
            let mut state = previous
                .remove(node)
                .filter(|state| state.menus == props["menus"])
                .unwrap_or_else(|| MenubarState {
                    menus: props["menus"].clone(),
                    model: menubar::model(props),
                    visible: false,
                });
            state.visible = bar_visible(row, size);
            if focused != Some(*node) || !state.visible {
                state.model.close();
            }
            self.0.insert(*node, state);
        }
    }

    pub(super) fn get(&self, node: NodeId) -> Option<&Menubar> {
        self.0.get(&node).map(|state| &state.model)
    }

    pub(super) fn visible(&self, node: NodeId) -> Option<&Menubar> {
        self.0
            .get(&node)
            .filter(|state| state.visible)
            .map(|state| &state.model)
    }
}

pub(super) type NavigationReceiver = Receiver<Key>;

pub(super) enum SessionInput {
    Terminal(Event),
    Navigation(Key),
}

pub(super) fn read_input(navigation: &mut Option<NavigationReceiver>) -> io::Result<SessionInput> {
    while let Some(receiver) = navigation {
        // Device polling and bindings belong to the host. A short wait on
        // terminal input also lets this loop service the host's channel.
        if event::poll(Duration::ZERO)? {
            return event::read().map(SessionInput::Terminal);
        }
        match receiver.try_recv() {
            Ok(key) => return Ok(SessionInput::Navigation(key)),
            Err(TryRecvError::Disconnected) => *navigation = None,
            Err(TryRecvError::Empty) => {
                if event::poll(Duration::from_millis(16))? {
                    return event::read().map(SessionInput::Terminal);
                }
            }
        }
    }
    event::read().map(SessionInput::Terminal)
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
        if self.editing || self.handle_menubar_key(key, false) {
            return;
        }
        // Keep controller movement inside existing Console focus scopes.
        if matches!(
            self.selectables.get(self.app.selected_index()),
            Some(Selectable::ContextMenuTrigger(trigger)) if trigger.open
        ) || matches!(
            self.selectables.get(self.app.selected_index()),
            Some(Selectable::AlertDialogTrigger(trigger)) if trigger.open
        ) {
            return;
        }
        match key {
            Key::Up => self.move_menubar_cursor(true),
            Key::Down => self.move_menubar_cursor(false),
            _ => {}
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
            MenubarKeyResult::Selected(selection) => {
                if let Some(action) = menubar::action(self.core.tree(), node, selection) {
                    let ctx = self.core.tree_mut().fire_action(action);
                    if ctx.is_dirty() {
                        self.core.tree_mut().mark_dirty();
                    }
                    self.build_layout();
                }
            }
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
    fit_to_width(instructions, width.saturating_sub(1))
}

fn content_width(width: usize) -> usize {
    width.saturating_sub(MARGIN + 1)
}

pub(super) fn bar_visible(row: u16, (width, height): (u16, u16)) -> bool {
    // Leave room beyond the three-cell trigger prefix and above the footer.
    // These bounds also leave popup space above the trigger if needed.
    content_width(usize::from(width)) > 3 && row < height.saturating_sub(1)
}

pub(super) fn render_bar(
    model: &Menubar,
    focused: bool,
    dimmed: bool,
    width: usize,
    row: u16,
    output: &mut impl FrameOutput,
) -> io::Result<()> {
    let budget = content_width(width);
    let active = model.active_menu().filter(|_| focused);
    let open = model.open_menu();
    let mut labels: Vec<_> = model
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
        let mut required = display_width(&labels[active]);
        start = active;
        while start > 0 {
            required += display_width(&labels[start - 1]) + 1;
            if required > budget {
                break;
            }
            start -= 1;
        }
    }

    let mut remaining = budget;
    let mut spans = Vec::new();
    for (index, label) in labels.drain(start..).enumerate() {
        if remaining == 0 {
            break;
        }
        if index != 0 {
            spans.push(" ".to_owned().reset());
            remaining -= 1;
        }
        let length = display_width(&label).min(remaining);
        let text = fit_to_width(&label, length);
        let index = start + index;
        spans.push(styled(
            text,
            active == Some(index),
            dimmed || model.menus()[index].is_disabled(),
        ));
        remaining -= length;
    }
    output.print_spans(MARGIN as u16, row, &spans)
}

pub(super) fn render_popup(
    model: &Menubar,
    dimmed: bool,
    width: usize,
    trigger_row: u16,
    footer_row: u16,
    output: &mut impl FrameOutput,
) -> io::Result<()> {
    let Some(menu) = model.open_menu() else {
        return Ok(());
    };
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

    // Paint complete rows over the existing content in both presenters.
    let budget = content_width(width);
    for offset in 0..visible {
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
        output.print_spans(
            0,
            row + offset as u16,
            &[
                " ".repeat(MARGIN).reset(),
                styled(
                    fit_to_width(&text, budget),
                    focused,
                    dimmed || item.is_none_or(|item| item.is_disabled()),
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
