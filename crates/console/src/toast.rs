//! Console scheduling for the shared Toast lifecycle.

pub use mikui_core::components::{ToastPlacement, ToastViewport};
pub use mikui_core::headless::toast::{Toast, ToastId, ToastStack, ToastTarget, ToastVariant};
use std::time::Instant;

/// Bounded notifications and absolute deadlines for one Console host.
/// Share [`crate::Mikui::toasts`] with button callbacks to enqueue during a session.
#[derive(Default)]
pub struct ConsoleToastStack {
    stack: ToastStack,
    deadlines: Vec<(ToastId, Instant)>,
}

impl ConsoleToastStack {
    pub const ACTIVE_CAP: usize = 8;
    pub const VISIBLE_CAP: usize = 3;

    pub fn stack(&self) -> &ToastStack {
        &self.stack
    }

    /// Enqueue a notification, dismissing the oldest at capacity.
    pub fn push(
        &mut self,
        variant: ToastVariant,
        message: impl Into<String>,
        deadline: Option<Instant>,
    ) -> ToastId {
        if self.stack.active().len() == Self::ACTIVE_CAP {
            self.apply(ToastTarget::Dismiss(self.stack.active()[0].id));
        }
        let id = self.stack.push(variant, message);
        if let Some(deadline) = deadline {
            self.deadlines.push((id, deadline));
        }
        id
    }

    pub fn apply(&mut self, target: ToastTarget) -> bool {
        if let ToastTarget::Dismiss(id) = target {
            self.deadlines.retain(|(pending, _)| *pending != id);
        }
        self.stack.apply(target)
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.deadlines.iter().map(|(_, deadline)| *deadline).min()
    }

    /// Dismiss all due IDs in insertion order. Returns the number dismissed.
    pub fn expire(&mut self, now: Instant) -> usize {
        let mut count = 0;
        self.deadlines.retain(|&(id, deadline)| {
            if deadline > now {
                return true;
            }
            count += usize::from(self.stack.apply(ToastTarget::Dismiss(id)));
            false
        });
        count
    }

    /// Whole cards in newest-first order. Compact cards occupy a single line.
    pub fn visible(&self, mut rows: u16) -> impl Iterator<Item = &Toast> {
        self.stack
            .active()
            .iter()
            .rev()
            .take(Self::VISIBLE_CAP)
            .take_while(move |toast| {
                let height = if toast.minimised { 1 } else { 2 };
                if rows < height {
                    return false;
                }
                rows -= height;
                true
            })
    }

    pub fn toggle_history_visible(&mut self) {
        self.stack.toggle_history_visible();
    }

    pub fn clear_history(&mut self) {
        self.stack.clear_history();
    }
}

/// Keep the browsed ID while visible. After removal, choose the closest
/// surviving neighbour in the previous order, preferring the older row on
/// ties. A newly arrived or exposed row must never inherit the cursor.
pub fn recover_selection(
    selected: Option<ToastId>,
    previous: &[ToastId],
    visible: &[ToastId],
) -> Option<ToastId> {
    let id = selected?;
    if visible.contains(&id) {
        return Some(id);
    }
    let index = previous.iter().position(|old| *old == id)?;
    previous
        .iter()
        .enumerate()
        .filter(|(_, old)| visible.contains(old))
        .min_by_key(|(i, _)| (i.abs_diff(index), *i < index))
        .map(|(_, old)| *old)
}
