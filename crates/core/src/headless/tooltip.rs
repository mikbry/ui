//! Caller-owned tooltip visibility with injected elapsed time.

use std::time::Duration;

/// Hover/focus visibility state for one tooltip anchor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TooltipState {
    hovered: bool,
    focused: bool,
    disabled: bool,
    visible: bool,
    show_delay: Duration,
    hide_delay: Duration,
    pending: Option<(bool, Duration)>,
    dismissed: bool,
}

impl TooltipState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a tooltip with a hover show delay and a pointer-leave grace
    /// period. Both delays default to zero with [`Self::new`].
    /// Focus shows immediately and blur hides immediately unless still hovered.
    pub fn with_delays(show_delay: Duration, hide_delay: Duration) -> Self {
        Self {
            show_delay,
            hide_delay,
            ..Self::default()
        }
    }

    /// Whether the tooltip should currently be drawn.
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Advances a pending transition by the elapsed time since the last
    /// update. Account for elapsed time before delivering a new trigger
    /// change so the new transition starts at that change.
    pub fn advance(&mut self, elapsed: Duration) {
        if let Some((visible, remaining)) = self.pending {
            let remaining = remaining.saturating_sub(elapsed);
            if remaining.is_zero() {
                self.visible = visible;
                self.pending = None;
            } else {
                self.pending = Some((visible, remaining));
            }
        }
    }

    pub fn is_hovered(&self) -> bool {
        self.hovered
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// Suppresses the tooltip regardless of hover/focus — e.g. while its
    /// anchor control is itself disabled.
    pub fn set_disabled(&mut self, disabled: bool) {
        if self.disabled == disabled {
            return;
        }
        self.disabled = disabled;
        if disabled {
            self.transition_to(false, Duration::ZERO);
        } else if self.focused {
            self.transition_to(true, Duration::ZERO);
        } else if self.hovered {
            self.transition_to(true, self.show_delay);
        }
    }

    /// Call when the pointer enters the anchor's hit region.
    pub fn pointer_enter(&mut self) {
        if self.hovered {
            return;
        }
        self.hovered = true;
        if !self.disabled && !self.focused {
            self.transition_to(true, self.show_delay);
        }
    }

    /// Call when the pointer leaves the anchor's hit region.
    pub fn pointer_leave(&mut self) {
        if !self.hovered {
            return;
        }
        self.hovered = false;
        if !self.focused {
            self.dismissed = false;
        }
        if !self.disabled && !self.focused {
            self.transition_to(false, self.hide_delay);
        }
    }

    /// Call with the anchor's current keyboard/gamepad focus state.
    pub fn set_focused(&mut self, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        if !self.hovered && !focused {
            self.dismissed = false;
        }
        if !self.disabled {
            self.transition_to(self.hovered || focused, Duration::ZERO);
        }
    }

    /// Time until the next visibility transition, for a host wakeup or timer.
    pub fn pending_delay(&self) -> Option<Duration> {
        self.pending.map(|(_, remaining)| remaining)
    }

    /// Dismiss now, suppressing reopening until pointer and focus both leave.
    pub fn dismiss(&mut self) {
        self.dismissed = self.hovered || self.focused;
        self.visible = false;
        self.pending = None;
    }

    fn transition_to(&mut self, visible: bool, delay: Duration) {
        if !self.hovered && !self.focused {
            self.dismissed = false;
        }
        let visible = visible && !self.dismissed;
        self.pending = if self.visible == visible || delay.is_zero() {
            self.visible = visible;
            None
        } else {
            Some((visible, delay))
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOW: Duration = Duration::from_millis(300);
    const HIDE: Duration = Duration::from_millis(100);

    #[test]
    fn hidden_by_default() {
        assert!(!TooltipState::new().is_visible());
    }

    #[test]
    fn dismissal_cancels_pending_show_and_waits_for_both_sources_to_leave() {
        let mut t = TooltipState::with_delays(SHOW, HIDE);
        t.pointer_enter();
        assert_eq!(t.pending_delay(), Some(SHOW));
        t.advance(SHOW / 2);
        assert_eq!(t.pending_delay(), Some(SHOW / 2));
        t.dismiss();
        assert_eq!(t.pending_delay(), None);
        t.set_focused(true);
        t.advance(SHOW);
        assert!(!t.is_visible());
        t.pointer_leave();
        assert!(!t.is_visible());
        t.set_focused(false);
        t.set_focused(true);
        assert!(t.is_visible());
        t.dismiss();
        t.set_focused(false);
        t.pointer_enter();
        assert!(!t.is_visible());
        t.advance(SHOW);
        assert!(t.is_visible());
    }

    #[test]
    fn hover_alone_shows_it() {
        let mut t = TooltipState::new();
        t.pointer_enter();
        assert!(t.is_visible());
    }

    #[test]
    fn focus_alone_shows_it_not_hover_only() {
        let mut t = TooltipState::new();
        t.set_focused(true);
        assert!(t.is_visible(), "focus alone must show the tooltip");
    }

    #[test]
    fn hover_leaving_while_focused_keeps_it_shown() {
        let mut t = TooltipState::new();
        t.pointer_enter();
        t.set_focused(true);
        t.pointer_leave();
        assert!(t.is_visible(), "focus still holds it open after hover ends");
    }

    #[test]
    fn blur_while_hovered_keeps_it_shown() {
        let mut t = TooltipState::new();
        t.set_focused(true);
        t.pointer_enter();
        t.set_focused(false);
        assert!(t.is_visible(), "hover still holds it open after blur");
    }

    #[test]
    fn both_off_hides_it() {
        let mut t = TooltipState::new();
        t.pointer_enter();
        t.set_focused(true);
        t.pointer_leave();
        t.set_focused(false);
        assert!(!t.is_visible());
    }

    #[test]
    fn disabled_suppresses_hover_and_focus() {
        let mut t = TooltipState::new();
        t.set_disabled(true);
        t.pointer_enter();
        t.set_focused(true);
        assert!(!t.is_visible());
    }

    #[test]
    fn pointer_leave_without_enter_is_a_no_op() {
        let mut t = TooltipState::new();
        t.pointer_leave();
        assert!(!t.is_hovered());
        assert!(!t.is_visible());
    }

    #[test]
    fn leaving_before_show_cancels_the_delay_and_reentry_starts_over() {
        let mut t = TooltipState::with_delays(SHOW, HIDE);
        t.pointer_enter();
        t.advance(SHOW / 2);
        assert!(!t.is_visible());
        t.pointer_leave();
        t.advance(SHOW);
        assert!(!t.is_visible());

        t.pointer_enter();
        t.advance(SHOW / 2);
        t.pointer_enter();
        assert!(!t.is_visible());
        t.advance(SHOW / 2);
        assert!(t.is_visible());
    }

    #[test]
    fn reentering_during_hide_grace_keeps_it_open() {
        let mut t = TooltipState::with_delays(SHOW, HIDE);
        t.pointer_enter();
        t.advance(SHOW);
        t.pointer_leave();
        t.advance(HIDE / 2);
        assert!(t.is_visible());
        t.pointer_enter();
        t.advance(HIDE);
        assert!(t.is_visible());

        t.pointer_leave();
        t.advance(HIDE);
        assert!(!t.is_visible());
    }

    #[test]
    fn focus_bypasses_pending_show_and_preserves_visibility_while_hovered() {
        let mut t = TooltipState::with_delays(SHOW, HIDE);
        t.pointer_enter();
        t.advance(SHOW / 2);
        t.set_focused(true);
        assert!(t.is_visible());
        t.set_focused(false);
        assert!(t.is_visible());
        t.pointer_leave();
        t.advance(HIDE);
        assert!(!t.is_visible());
    }

    #[test]
    fn focus_cancels_pending_hide_and_blur_hides_immediately() {
        let mut t = TooltipState::with_delays(SHOW, HIDE);
        t.pointer_enter();
        t.advance(SHOW);
        t.pointer_leave();
        t.advance(HIDE / 2);
        t.set_focused(true);
        t.advance(HIDE);
        assert!(t.is_visible());
        t.set_focused(false);
        assert!(!t.is_visible());
    }

    #[test]
    fn disabling_cancels_outstanding_transitions() {
        let mut t = TooltipState::with_delays(SHOW, HIDE);
        t.pointer_enter();
        t.advance(SHOW / 2);
        t.set_disabled(true);
        t.advance(SHOW);
        assert!(!t.is_visible());
        t.set_disabled(false);
        t.advance(SHOW / 2);
        assert!(!t.is_visible());
        t.advance(SHOW / 2);
        assert!(t.is_visible());

        t.pointer_leave();
        assert!(t.is_visible());
        t.set_disabled(true);
        assert!(!t.is_visible());
        t.set_disabled(false);
        t.advance(HIDE);
        assert!(!t.is_visible());
    }
}
