//! Bounded keyboard/cursor projection of the shared generic Dialog lifecycle.
//!
//! One event-loop owner mounts uniquely identified panels and shares its stack
//! with foreign overlays. Route each key here once, before background controls;
//! a foreign `target` belongs to its host, never to a lower Dialog. Apply returned
//! focus immediately, then notify application code with no owner borrow held.
//! No tree walker, mouse capture, outside-press dismissal or terminal mode changes.
use std::{
    collections::{HashMap, HashSet},
    io::{self, Write},
    sync::Arc,
};

use crossterm::{
    cursor::MoveTo,
    event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    queue,
    style::Print,
};
use mikui_core::{
    geometry::{Point, Rect, Size},
    headless::{Dialog, DialogCloseRequest, DialogClosed, DialogOpenReason, DialogOpened},
    overlay::OverlayStack,
};
use mikui_runtime::NodeId;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Local to this owner and successful opening life; save before validation or
/// deferred work. Unmount/remount, reopen and another owner invalidate it.
#[derive(Clone, Debug)]
pub struct DialogGeneration {
    owner: Arc<()>,
    node: NodeId,
    life: u64,
}

/// Only explicit, accepted application controls carry Cancel/Confirm meaning.
/// Enter/Space on ordinary content produce an activation without closing.
#[derive(Clone, Copy, Debug)]
pub enum ConsoleDialogCloseRequest {
    CloseControl(NodeId),
    Cancel(NodeId),
    Confirm(NodeId),
    Programmatic,
}

#[derive(Debug, Default)]
pub struct DialogKeyOutcome {
    /// Snapshot of the top owner before this event, including foreign overlays.
    pub target: Option<NodeId>,
    pub consumed: bool,
    pub activate: Option<(DialogGeneration, NodeId)>,
    pub closed: Option<DialogClosed>,
}

struct Panel {
    model: Dialog,
    rect: Option<Rect>,
    paintable: bool,
    owned: Vec<NodeId>,
    focus: Option<NodeId>,
    life: u64,
}

/// Retained modal owners on one host event loop. Identities must be disjoint
/// from all other mounted panels and controls, using exact live generations.
/// The host supplies eligibility (mounted, visible, enabled, focusable, not
/// inert) and refreshes ownership after content changes, even while covered.
pub struct ConsoleDialogLayer {
    owner: Arc<()>,
    stack: OverlayStack,
    panels: HashMap<NodeId, Panel>,
    serial: u64,
    tails: HashSet<KeyCode>,
}

impl Default for ConsoleDialogLayer {
    fn default() -> Self {
        Self {
            owner: Arc::new(()),
            stack: OverlayStack::new(),
            panels: HashMap::new(),
            serial: 0,
            tails: HashSet::new(),
        }
    }
}

impl ConsoleDialogLayer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stack(&self) -> &OverlayStack {
        &self.stack
    }

    /// Foreign owners may mutate only their own entries. After foreign removal
    /// refresh the exposed Dialog before the NEXT event; never redispatch the
    /// event that removed an overlay. Do not remove mounted Dialog entries here.
    pub fn stack_mut(&mut self) -> &mut OverlayStack {
        &mut self.stack
    }

    pub fn mount(&mut self, node: NodeId) -> bool {
        if self.panels.contains_key(&node) {
            return false;
        }
        self.panels.insert(
            node,
            Panel {
                model: Dialog::new(node),
                rect: None,
                paintable: false,
                owned: Vec::new(),
                focus: None,
                life: 0,
            },
        );
        true
    }

    pub fn is_open(&self, node: NodeId) -> bool {
        self.panels.get(&node).is_some_and(|p| p.model.is_open())
    }

    pub fn generation(&self, node: NodeId) -> Option<DialogGeneration> {
        self.panels
            .get(&node)
            .filter(|p| p.model.is_open())
            .map(|p| DialogGeneration {
                owner: self.owner.clone(),
                node,
                life: p.life,
            })
    }

    /// Actual Dialog cursor only for the current topmost panel. Covered owners
    /// retain their local cursor but cannot steal foreign focus or paint over it.
    pub fn focus(&self) -> Option<NodeId> {
        self.stack
            .top_node()
            .and_then(|n| self.panels.get(&n)?.focus)
    }

    /// Repeated open is a no-op, preserving opener, order, cursor and life.
    /// Bounds are integer terminal cells; the last column is left unused to
    /// avoid autowrap. A zero/tiny viewport rejects opening without a transition.
    pub fn open(
        &mut self,
        node: NodeId,
        reason: DialogOpenReason,
        viewport: (u16, u16),
        owned: Vec<NodeId>,
        eligible: impl Fn(NodeId) -> bool,
    ) -> Option<DialogOpened> {
        let rect = panel_rect(viewport)?;
        let p = self.panels.get_mut(&node)?;
        // Capture only an actual eligible prior focus, as the DOM host does.
        // A later refresh must not turn an initially absent capture into one.
        let reason = match reason {
            DialogOpenReason::Programmatic { return_focus } => DialogOpenReason::Programmatic {
                return_focus: return_focus.filter(|n| eligible(*n)),
            },
            reason => reason,
        };
        let owned: Vec<_> = owned.into_iter().filter(|n| *n != node).collect();
        let opened = p
            .model
            .open(&mut self.stack, reason, rect, owned.clone(), &eligible)?;
        self.serial = self.serial.checked_add(1).expect("Dialog life exhausted");
        p.life = self.serial;
        p.rect = Some(rect);
        p.paintable = true;
        p.owned = owned;
        p.focus = Some(opened.focus);
        Some(opened)
    }

    /// Resize/reconcile without a new life. Invalid cell bounds leave the prior
    /// entry intact but suppress painting; the host can explicitly close it.
    /// Eligible ownership refreshes even then. Valid resize never auto-reopens.
    pub fn refresh(
        &mut self,
        node: NodeId,
        viewport: (u16, u16),
        owned: Vec<NodeId>,
        eligible: impl Fn(NodeId) -> bool,
    ) -> bool {
        let Some(p) = self.panels.get_mut(&node).filter(|p| p.model.is_open()) else {
            return false;
        };
        let rect = panel_rect(viewport);
        p.paintable = rect.is_some();
        if let Some(rect) = rect {
            p.rect = Some(rect);
        }
        p.owned = owned.into_iter().filter(|n| *n != node).collect();
        self.reconcile(node, &eligible);
        true
    }

    fn reconcile(&mut self, node: NodeId, eligible: &impl Fn(NodeId) -> bool) {
        let Some(p) = self.panels.get_mut(&node) else {
            return;
        };
        // A nonpaintable viewport keeps the last valid stack geometry while
        // refreshing live identities. It remains modal until explicitly closed.
        let Some(rect) = p.rect else { return };
        p.model
            .refresh(&mut self.stack, rect, p.owned.clone(), eligible);
        if self.stack.top_node() == Some(node) {
            let owned = self.stack.top_owned();
            if !p.focus.is_some_and(|n| owned.contains(&n)) {
                p.focus = Some(owned.first().copied().unwrap_or(node));
            }
        }
    }

    /// Refresh controls/eligibility before requesting closure. Apply refocus
    /// before callbacks; rejected/stale/duplicate requests have no notification.
    pub fn request_close(
        &mut self,
        generation: &DialogGeneration,
        request: ConsoleDialogCloseRequest,
        eligible: impl Fn(NodeId) -> bool,
    ) -> Option<DialogClosed> {
        if !Arc::ptr_eq(&self.owner, &generation.owner)
            || !self
                .panels
                .get(&generation.node)
                .is_some_and(|p| p.life == generation.life)
        {
            return None;
        }
        let request = match request {
            ConsoleDialogCloseRequest::CloseControl(n) => DialogCloseRequest::CloseControl(n),
            ConsoleDialogCloseRequest::Cancel(n) => DialogCloseRequest::Cancel(n),
            ConsoleDialogCloseRequest::Confirm(n) => DialogCloseRequest::Confirm(n),
            ConsoleDialogCloseRequest::Programmatic => DialogCloseRequest::Programmatic,
        };
        self.close(generation.node, request, &eligible)
    }

    fn close(
        &mut self,
        node: NodeId,
        request: DialogCloseRequest,
        eligible: &impl Fn(NodeId) -> bool,
    ) -> Option<DialogClosed> {
        self.reconcile(node, eligible);
        let p = self.panels.get_mut(&node)?;
        let closed = p.model.close(&mut self.stack, request, eligible)?;
        p.focus = None;
        p.owned.clear();
        p.rect = None;
        p.paintable = false;
        // Restore a surviving Dialog's local cursor before notifying the host.
        if let Some(top) = self.stack.top_node() {
            self.reconcile(top, eligible);
            if let Some(target) = closed.refocus {
                if let Some(p) = self.panels.get_mut(&top) {
                    p.focus = Some(target);
                }
            }
        }
        Some(closed)
    }

    /// `handled` means a descendant editor consumed this event. Modified keys
    /// and all repeat/release events stay modal-owned without activating. Known
    /// tails remain consumed across synchronous close/reopen or foreign exposure.
    /// Legacy terminals may report autorepeat as fresh Press: physical held-key
    /// suppression cannot be promised without repeat/release protocol metadata.
    pub fn key(
        &mut self,
        key: KeyEvent,
        handled: bool,
        eligible: impl Fn(NodeId) -> bool,
    ) -> DialogKeyOutcome {
        let target = self.stack.top_node();
        let mut result = DialogKeyOutcome {
            target,
            consumed: target.is_some_and(|n| self.is_open(n)),
            ..Default::default()
        };
        if key.kind != KeyEventKind::Press {
            result.consumed |= self.tails.contains(&key.code);
            if key.kind == KeyEventKind::Release {
                self.tails.remove(&key.code);
            }
            return result;
        }
        if !result.consumed {
            return result;
        }
        if matches!(
            key.code,
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Tab | KeyCode::BackTab
        ) {
            self.tails.insert(key.code);
        }
        let node = target.unwrap();
        self.reconcile(node, &eligible);
        if handled {
            return result;
        }
        let reverse = key.code == KeyCode::BackTab
            || (key.code == KeyCode::Tab && key.modifiers == KeyModifiers::SHIFT);
        if !key.modifiers.is_empty() && !(reverse && key.modifiers == KeyModifiers::SHIFT) {
            return result;
        }
        match key.code {
            KeyCode::Esc => result.closed = self.close(node, DialogCloseRequest::Escape, &eligible),
            KeyCode::Tab | KeyCode::BackTab => {
                let owned = self.stack.top_owned();
                let p = self.panels.get_mut(&node).unwrap();
                let current = owned.iter().position(|n| Some(*n) == p.focus);
                let next = match (current, reverse) {
                    _ if owned.is_empty() => None,
                    (Some(i), true) => Some((i + owned.len() - 1) % owned.len()),
                    (Some(i), false) => Some((i + 1) % owned.len()),
                    (None, true) => Some(owned.len() - 1),
                    (None, false) => Some(0),
                };
                p.focus = Some(next.map(|i| owned[i]).unwrap_or(node));
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let Some(focus) = self.focus().filter(|n| self.stack.top_owned().contains(n)) {
                    result.activate = Some((self.generation(node).unwrap(), focus));
                }
            }
            _ => {}
        }
        result
    }

    pub fn unmount(
        &mut self,
        node: NodeId,
        eligible: impl Fn(NodeId) -> bool,
    ) -> Option<DialogClosed> {
        let closed = self.close(node, DialogCloseRequest::Unmount, &eligible);
        self.panels.remove(&node);
        closed
    }

    /// Remove only owned entries, top first, returning one Unmount per open
    /// life. Foreign overlays survive. Focus results are validated against the
    /// final surviving stack; consume ALL focus results before any callbacks.
    /// No pending actions or raw mode are retained. Call before terminal cleanup.
    pub fn shutdown(&mut self, eligible: impl Fn(NodeId) -> bool) -> Vec<(NodeId, DialogClosed)> {
        let mut nodes: Vec<_> = self.panels.keys().copied().collect();
        nodes.sort_by_key(|n| std::cmp::Reverse(self.panels[n].life));
        let removed: HashSet<_> = self
            .panels
            .iter()
            .flat_map(|(n, p)| std::iter::once(*n).chain(p.owned.iter().copied()))
            .collect();
        let mut closed: Vec<_> = nodes
            .into_iter()
            .filter_map(|n| self.unmount(n, &eligible).map(|c| (n, c)))
            .collect();
        // A child may have returned a parent control before the parent's own
        // Unmount. Never expose that intermediate, now-dead focus destination.
        for (_, event) in &mut closed {
            event.refocus = event.refocus.filter(|n| {
                !removed.contains(n)
                    && eligible(*n)
                    && self.stack.top().is_none_or(|top| top.owned.contains(n))
            });
        }
        self.tails.clear();
        closed
    }

    /// Paint only the topmost owned panel, clipped by grapheme display cells.
    /// Control characters are discarded; the host paints its background first
    /// on every redraw, including close/resize, to erase stale panel rows.
    pub fn paint(&self, output: &mut impl Write, lines: &[&str]) -> io::Result<()> {
        let Some(rect) = self
            .stack
            .top_node()
            .and_then(|n| self.panels.get(&n).filter(|p| p.paintable)?.rect)
        else {
            return Ok(());
        };
        let width = rect.size.width as usize;
        for row in 0..rect.size.height as usize {
            let mut cells = 0;
            let mut text = String::new();
            for cluster in lines.get(row).copied().unwrap_or("").graphemes(true) {
                if cluster.chars().any(char::is_control) {
                    continue;
                }
                let next = UnicodeWidthStr::width(cluster);
                if cells + next > width {
                    break;
                }
                cells += next;
                text.push_str(cluster);
            }
            text.push_str(&" ".repeat(width - cells));
            queue!(
                output,
                MoveTo(rect.origin.x as u16, rect.origin.y as u16 + row as u16),
                Print(text)
            )?;
        }
        Ok(())
    }
}

fn panel_rect((columns, rows): (u16, u16)) -> Option<Rect> {
    let columns = columns.checked_sub(1)?;
    if columns == 0 || rows == 0 {
        return None;
    }
    let width = columns.min(52);
    let height = rows.min(8);
    Some(Rect::new(
        Point::new(((columns - width) / 2) as f32, ((rows - height) / 2) as f32),
        Size::new(width as f32, height as f32),
    ))
}
