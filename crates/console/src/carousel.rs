//! Bounded manual Carousel projection, using the shared headless model.
//!
//! The host owns slide data and surrounding focus. Call `refresh` before paint
//! and input after model/content/terminal changes. Only the selected slide is
//! requested. Only visible action rows enter the local focus order. Tab leaves
//! this surface at either end; descendants keep their editing/navigation keys.
//! No raw mode, timers, shared-tree schema or retained layout is introduced.

use crossterm::{
    cursor::MoveTo,
    event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    queue,
    style::Print,
};
use mikui_core::headless::{Carousel, CarouselOrientation, Focusable, HeadlessComponent};
use mikui_runtime::NodeId;
use std::io::{self, Write};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarouselFocus {
    Navigation,
    Previous,
    Next,
    Slide(NodeId),
}

/// A terminal row. Actions must have unique, stable identities within a slide.
/// Disabled rows keep focus but cannot activate, like previous/next boundaries.
#[derive(Debug, Clone)]
pub enum CarouselLine {
    Text(String),
    Action {
        id: NodeId,
        label: String,
        disabled: bool,
    },
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CarouselKeyOutcome {
    pub consumed: bool,
    pub activate: Option<NodeId>,
}

pub struct ConsoleCarousel {
    model: Carousel,
    focus: Option<CarouselFocus>,
    size: Option<(u16, u16)>,
    selected: Option<usize>,
    lines: Vec<CarouselLine>,
}

impl ConsoleCarousel {
    pub fn new(mut model: Carousel) -> Self {
        model.blur();
        Self {
            model,
            focus: None,
            size: None,
            selected: None,
            lines: Vec::new(),
        }
    }

    pub fn model(&self) -> &Carousel {
        &self.model
    }

    /// Host updates use the existing headless API. Refresh afterwards. Input
    /// and paint also reject a stale selected-slide snapshot defensively.
    pub fn model_mut(&mut self) -> &mut Carousel {
        &mut self.model
    }

    pub fn focus(&self) -> Option<CarouselFocus> {
        self.focus
    }

    fn sync_focus(&mut self) {
        if self.focus == Some(CarouselFocus::Navigation) && self.size.is_some() {
            self.model.focus();
        } else {
            self.model.blur();
        }
    }

    fn reconcile_selection(&mut self) {
        if self.selected != self.model.selected() {
            self.lines.clear();
            self.selected = self.model.selected();
            if matches!(self.focus, Some(CarouselFocus::Slide(_))) {
                self.focus = Some(CarouselFocus::Navigation);
            }
        }
        self.sync_focus();
    }

    /// Hide/unmount/invalid resize: discard all local focus and slide rows.
    /// Reentry requires refresh and explicit host focus; selection survives.
    pub fn suspend(&mut self) {
        self.size = None;
        self.lines.clear();
        self.focus = None;
        self.sync_focus();
    }

    /// Refresh geometry and selected content without stealing host focus.
    /// Below 24 columns or 6 rows the projection has no paint or input.
    /// The final column and row are reserved to avoid autowrap/scrolling.
    pub fn refresh(
        &mut self,
        columns: u16,
        rows: u16,
        slide: impl FnOnce(usize) -> Vec<CarouselLine>,
    ) -> bool {
        if columns < 24 || rows < 6 {
            self.suspend();
            return false;
        }
        self.size = Some((columns, rows));
        self.reconcile_selection();
        self.lines = self.model.selected().map(slide).unwrap_or_default();
        self.lines.truncate(usize::from(rows - 4));
        if let Some(CarouselFocus::Slide(id)) = self.focus {
            if !self.lines.iter().any(
                |line| matches!(line, CarouselLine::Action { id: row_id, .. } if *row_id == id),
            ) {
                self.focus = Some(CarouselFocus::Navigation);
            }
        }
        self.sync_focus();
        true
    }

    fn order(&self) -> Vec<CarouselFocus> {
        let mut order = vec![
            CarouselFocus::Navigation,
            CarouselFocus::Previous,
            CarouselFocus::Next,
        ];
        for line in &self.lines {
            if let CarouselLine::Action { id, .. } = line {
                let focus = CarouselFocus::Slide(*id);
                if !order.contains(&focus) {
                    order.push(focus);
                }
            }
        }
        order
    }

    /// Enter from a surrounding host control (or blur with `None`). Invalid
    /// targets fail without changing focus. Unavailable chrome retains focus.
    pub fn set_focus(&mut self, focus: Option<CarouselFocus>) -> bool {
        self.reconcile_selection();
        if focus.is_some_and(|target| self.size.is_none() || !self.order().contains(&target)) {
            return false;
        }
        self.focus = focus;
        self.sync_focus();
        true
    }

    /// Route crossterm input. Navigation repeats are allowed; activation fires
    /// only on press. Releases, modified keys, activation on navigation, and
    /// descendant editing keys remain host-owned. A boundary Tab blurs and
    /// returns unconsumed so the host can move to a surrounding control.
    pub fn key(&mut self, key: KeyEvent) -> CarouselKeyOutcome {
        self.reconcile_selection();
        let mut result = CarouselKeyOutcome::default();
        let Some(focus) = self.focus.filter(|_| self.size.is_some()) else {
            return result;
        };
        if key.kind == KeyEventKind::Release {
            return result;
        }
        let backwards = key.code == KeyCode::BackTab
            || (key.code == KeyCode::Tab && key.modifiers == KeyModifiers::SHIFT);
        if (key.code == KeyCode::Tab || key.code == KeyCode::BackTab)
            && (key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT)
        {
            let order = self.order();
            let position = order.iter().position(|target| *target == focus).unwrap();
            let next = if backwards {
                position.checked_sub(1)
            } else {
                position.checked_add(1).filter(|i| *i < order.len())
            };
            self.focus = next.map(|i| order[i]);
            self.sync_focus();
            result.consumed = next.is_some();
            return result;
        }
        if !key.modifiers.is_empty() {
            return result;
        }
        if focus == CarouselFocus::Navigation {
            let name = match key.code {
                KeyCode::Left => "ArrowLeft",
                KeyCode::Right => "ArrowRight",
                KeyCode::Up => "ArrowUp",
                KeyCode::Down => "ArrowDown",
                KeyCode::Home => "Home",
                KeyCode::End => "End",
                _ => return result,
            };
            result.consumed = self.model.navigation_key(name);
            self.reconcile_selection();
        } else if key.kind == KeyEventKind::Press
            && matches!(key.code, KeyCode::Enter | KeyCode::Char(' '))
        {
            result.consumed = true;
            match focus {
                CarouselFocus::Previous => self.model.previous(),
                CarouselFocus::Next => self.model.next(),
                CarouselFocus::Slide(id) => {
                    if self.lines.iter().any(|line| matches!(line, CarouselLine::Action { id: row_id, disabled: false, .. } if *row_id == id)) {
                        result.activate = Some(id);
                    }
                }
                CarouselFocus::Navigation => unreachable!(),
            }
            self.reconcile_selection();
        }
        result
    }

    /// Paint only selected rows, clipping graphemes and removing terminal
    /// controls. The host clears old bounds on resize/hide and flushes output.
    /// No content callback or user action runs during paint.
    pub fn paint(&mut self, output: &mut impl Write) -> io::Result<()> {
        self.reconcile_selection();
        let Some((columns, rows)) = self.size else {
            return Ok(());
        };
        let position = self.model.selected().map_or_else(
            || "No slides".into(),
            |i| format!("Slide {} of {}", i + 1, self.model.slide_count()),
        );
        let axis = match self.model.state().orientation {
            CarouselOrientation::Horizontal => "Left/Right",
            CarouselOrientation::Vertical => "Up/Down",
        };
        let marker = |target| if self.focus == Some(target) { ">" } else { " " };
        let status = |available| if available { "" } else { " (disabled)" };
        let mut lines = vec![
            format!(
                "{} {position} | {axis}, Home/End{}",
                marker(CarouselFocus::Navigation),
                status(!self.model.is_disabled())
            ),
            format!(
                "{} Previous{}",
                marker(CarouselFocus::Previous),
                status(self.model.can_previous())
            ),
            format!(
                "{} Next{}",
                marker(CarouselFocus::Next),
                status(self.model.can_next())
            ),
        ];
        lines.extend(self.lines.iter().map(|line| match line {
            CarouselLine::Text(text) => format!("  {text}"),
            CarouselLine::Action {
                id,
                label,
                disabled,
            } => format!(
                "{} {label}{}",
                marker(CarouselFocus::Slide(*id)),
                status(!disabled)
            ),
        }));
        for row in 0..rows - 1 {
            let mut text = String::new();
            let mut width = 0;
            for cluster in lines
                .get(usize::from(row))
                .map(String::as_str)
                .unwrap_or("")
                .graphemes(true)
            {
                if cluster.chars().any(char::is_control) {
                    continue;
                }
                let cells = UnicodeWidthStr::width(cluster);
                if width + cells > usize::from(columns - 1) {
                    break;
                }
                width += cells;
                text.push_str(cluster);
            }
            text.push_str(&" ".repeat(usize::from(columns - 1) - width));
            queue!(output, MoveTo(0, row), Print(text))?;
        }
        Ok(())
    }
}
