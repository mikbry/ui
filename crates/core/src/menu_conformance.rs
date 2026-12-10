//! Shared cross-backend conformance script for a composed menu (#271):
//! one fixed sequence of [`crate::input::Key`] presses and the state that
//! must hold after each, run once per backend against that backend's own
//! [`MenuHarness`] adapter — rather than three hand-written tests that
//! merely happen to agree with each other.
//!
//! [`run_menu_conformance`] assumes a specific fixture: a menu with three
//! items — index 0 and 2 enabled, index 1 **disabled** — wired to a
//! trigger, nothing confirmed yet, and focus starting on that trigger.
//! It exercises, in one pass: opening from the trigger, arrow navigation
//! skipping the disabled item and wrapping, `Enter` firing the highlighted
//! item/closing/returning focus to the trigger, reopening (re-highlighting
//! rather than restarting), and `Escape` closing without firing, also
//! returning focus to the trigger. Every key in the script must be
//! consumed — a composed menu that lets any of these reach the host's own
//! input is exactly the bug class #271's acceptance criteria exist to
//! catch.
//!
//! This is deliberately *not* `#[cfg(test)]`: a `cfg(test)` item is
//! invisible outside the crate that declares it, and each backend's own
//! `MenuHarness` adapter + the call to `run_menu_conformance` live in
//! `mikui-wgpu`/`mikui-web`/`mikui-console`, not here.

use crate::input::Key;

/// Where keyboard focus currently sits, from a [`MenuHarness`]'s point of
/// view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuFocus {
    /// Focus is back on the control that opens the menu.
    Trigger,
    /// Focus is on an open menu's item at this index.
    Item(usize),
    /// Neither — nothing in this fixture currently holds focus (e.g.
    /// before the first `press`).
    None,
}

/// A harness's answer to "what does the menu look like right now" —
/// everything [`run_menu_conformance`]'s steps check. `fired` accumulates
/// every index confirmed so far (never cleared mid-script), so a step can
/// assert both "fired exactly once" and "nothing new fired since".
#[derive(Debug, Clone, PartialEq)]
pub struct MenuObservation {
    pub open: bool,
    pub highlighted: Option<usize>,
    pub fired: Vec<usize>,
    pub focus: MenuFocus,
    /// Whether the most recent `press` was consumed — the composed menu's
    /// equivalent of `mikui_core::input::Routed::is_consumed`. A backend
    /// whose overlay is open but still reports `false` here has a real bug:
    /// the host's own input would see the same key.
    pub consumed: bool,
}

/// What [`run_menu_conformance`] drives: a backend-specific adapter around
/// a composed menu (a `Dropdown`/`Select` plus whatever stands in for that
/// backend's overlay stack and focus tracking).
pub trait MenuHarness {
    /// Delivers one key, as a single logical press — never a repeat; a
    /// backend with its own key-repeat/arming concerns can ignore them
    /// here, since nothing in this script depends on them.
    fn press(&mut self, key: Key);

    /// The current state, immediately after the most recent `press`.
    /// Callers (just [`run_menu_conformance`] itself) call this exactly
    /// once per `press`, never batching several presses before checking.
    fn observe(&self) -> MenuObservation;
}

/// Runs the shared menu-conformance script (see this module's doc for the
/// fixture it assumes and what it covers) against `harness`. Panics with
/// the failing step's number and a description, plus the full
/// [`MenuObservation`], on the first mismatch.
pub fn run_menu_conformance(harness: &mut impl MenuHarness) {
    harness.press(Key::Enter);
    let o = harness.observe();
    assert!(
        o.consumed,
        "step 1 (open from the trigger): Enter must be consumed, got {o:?}"
    );
    assert!(o.open, "step 1: menu must open, got {o:?}");
    assert_eq!(
        o.highlighted,
        Some(0),
        "step 1: expected item 0 highlighted, got {o:?}"
    );
    assert_eq!(
        o.focus,
        MenuFocus::Item(0),
        "step 1: expected focus on item 0, got {o:?}"
    );

    harness.press(Key::Down);
    let o = harness.observe();
    assert!(
        o.consumed,
        "step 2 (ArrowDown skips the disabled item): must be consumed, got {o:?}"
    );
    assert_eq!(
        o.highlighted,
        Some(2),
        "step 2: expected item 2 highlighted (item 1 is disabled), got {o:?}"
    );

    harness.press(Key::Down);
    let o = harness.observe();
    assert_eq!(
        o.highlighted,
        Some(0),
        "step 3 (ArrowDown wraps back to the first item): got {o:?}"
    );

    harness.press(Key::Enter);
    let o = harness.observe();
    assert!(
        o.consumed,
        "step 4 (Enter fires the highlighted item and closes): must be consumed, got {o:?}"
    );
    assert!(!o.open, "step 4: menu must close on confirm, got {o:?}");
    assert_eq!(
        o.fired,
        vec![0],
        "step 4: expected item 0 to fire exactly once, got {o:?}"
    );
    assert_eq!(
        o.focus,
        MenuFocus::Trigger,
        "step 4: expected focus back on the trigger, got {o:?}"
    );

    harness.press(Key::Enter);
    let o = harness.observe();
    assert!(o.open, "step 5 (reopen): menu must reopen, got {o:?}");
    assert_eq!(
        o.highlighted,
        Some(0),
        "step 5: expected item 0 highlighted again (re-highlighted, not restarted), got {o:?}"
    );

    harness.press(Key::Escape);
    let o = harness.observe();
    assert!(
        o.consumed,
        "step 6 (Escape closes without firing): must be consumed, got {o:?}"
    );
    assert!(!o.open, "step 6: menu must close on Escape, got {o:?}");
    assert_eq!(
        o.fired,
        vec![0],
        "step 6: Escape must not fire anything new, got {o:?}"
    );
    assert_eq!(
        o.focus,
        MenuFocus::Trigger,
        "step 6: expected focus back on the trigger after Escape, got {o:?}"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Point, Rect, Size};
    use crate::headless::{Dropdown, Select};
    use crate::overlay::{OverlayBinding, OverlayMenu, OverlayStack};
    use mikui_runtime::NodeId;

    fn rect() -> Rect {
        Rect::new(Point::new(0.0, 0.0), Size::new(120.0, 24.0))
    }

    /// Reference harness, built directly on the headless `Dropdown`/
    /// `Select` plus a real [`OverlayStack`]/[`OverlayBinding`] — no
    /// backend at all — proves the script itself is correct (and stays
    /// green) independent of any wgpu/web/console integration, and that
    /// it holds for both components per the struct doc's own fixture.
    /// Uses the exact same `OverlayBinding::handle_key` every backend's
    /// own sync-glue module does, rather than a hand-rolled Escape
    /// branch, so this harness exercises the real shared mechanism too.
    struct ReferenceHarness<M> {
        stack: OverlayStack,
        binding: OverlayBinding,
        menu: M,
        fired: Vec<usize>,
        focus: MenuFocus,
        consumed: bool,
    }

    impl<M: OverlayMenu> MenuHarness for ReferenceHarness<M> {
        fn press(&mut self, key: Key) {
            if !self.menu.is_open() {
                if key.is_activation() {
                    self.binding
                        .open(&mut self.stack, &mut self.menu, rect(), vec![]);
                    self.focus = MenuFocus::Item(self.menu.selected_index().unwrap_or(0));
                    self.consumed = true;
                } else {
                    self.consumed = false;
                }
                return;
            }

            let outcome = self
                .binding
                .handle_key(&mut self.stack, &mut self.menu, key);
            self.consumed = outcome.consumed;
            if let Some(index) = outcome.confirmed {
                self.fired.push(index);
            }
            self.focus = match outcome.refocus {
                Some(_) => MenuFocus::Trigger,
                None => MenuFocus::Item(self.menu.selected_index().unwrap_or(0)),
            };
        }

        fn observe(&self) -> MenuObservation {
            MenuObservation {
                open: self.menu.is_open(),
                highlighted: if self.menu.is_open() {
                    self.menu.selected_index()
                } else {
                    None
                },
                fired: self.fired.clone(),
                focus: self.focus,
                consumed: self.consumed,
            }
        }
    }

    fn harness<M>(menu: M) -> ReferenceHarness<M> {
        ReferenceHarness {
            stack: OverlayStack::new(),
            binding: OverlayBinding::new(NodeId::from_raw(100, 0), NodeId::from_raw(99, 0)),
            menu,
            fired: Vec::new(),
            focus: MenuFocus::Trigger,
            consumed: false,
        }
    }

    #[test]
    fn reference_dropdown_passes_the_shared_script() {
        let menu = Dropdown::builder()
            .item("First")
            .item_disabled("Second")
            .item("Third")
            .build();
        run_menu_conformance(&mut harness(menu));
    }

    #[test]
    fn reference_select_passes_the_shared_script() {
        let menu = Select::builder()
            .item("First")
            .item_disabled("Second")
            .item("Third")
            .build();
        run_menu_conformance(&mut harness(menu));
    }
}
