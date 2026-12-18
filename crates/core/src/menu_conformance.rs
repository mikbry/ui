//! Shared cross-backend conformance script for a composed menu (#271):
//! one fixed sequence of [`crate::input::Key`] presses and the state that
//! must hold after each, run once per backend against that backend's own
//! [`MenuHarness`] adapter — rather than three hand-written tests that
//! merely happen to agree with each other.
//!
//! [`run_menu_conformance`] assumes a specific fixture: a menu with three
//! items — index 0 and 2 enabled, index 1 **disabled** — wired to a
//! trigger, nothing confirmed yet, and focus starting on that trigger,
//! with `fired` observed from the menu's own real `on_select` callback
//! (never inferred from "an activation key closed it") so a confirm that
//! closes the menu without actually firing `on_select` would be caught.
//! It exercises, in one pass: opening from the trigger, arrow navigation
//! skipping the disabled item and wrapping back to it, `Enter` firing the
//! highlighted item/closing/returning focus to the trigger, reopening
//! (re-highlighting rather than restarting — verified by ending the
//! previous highlight on a *different* item than the fixture's default,
//! so a restart-to-0 bug can't hide behind "it happened to land there
//! anyway"), and `Escape` closing without firing, also returning focus to
//! the trigger. Every key but the last must be consumed — a composed
//! menu that lets any of *those* reach the host's own input is exactly
//! the bug class #271's acceptance criteria exist to catch. The script
//! ends by reopening and pressing `Tab`: a non-modal entry doesn't trap
//! Tab the way a dialog's own Tab focus trap does, so this one key must
//! close the menu *without* being consumed, letting the host's own
//! native Tab-focus-traversal run immediately afterward.
//!
//! This is deliberately *not* `#[cfg(test)]`: a `cfg(test)` item is
//! invisible outside the crate that declares it, and each backend's own
//! `MenuHarness` adapter + the call to `run_menu_conformance` live in
//! `mikui-graphics`/`mikui-web`/`mikui-console`, not here.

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
    assert!(
        o.consumed,
        "step 3 (ArrowDown wraps back to the first item): must be consumed, got {o:?}"
    );
    assert_eq!(
        o.highlighted,
        Some(0),
        "step 3: expected the highlight to wrap back to item 0, got {o:?}"
    );

    // One more step down, off the fixture's own default-highlight item
    // (0) and onto item 2, before firing — so step 6's reopen (which
    // must *re*-highlight 2, not restart at 0) can't pass by accident
    // just because 0 happens to be both the fixture's default and what
    // just fired.
    harness.press(Key::Down);
    let o = harness.observe();
    assert!(
        o.consumed,
        "step 4 (ArrowDown skips the disabled item again): must be consumed, got {o:?}"
    );
    assert_eq!(
        o.highlighted,
        Some(2),
        "step 4: expected item 2 highlighted, got {o:?}"
    );

    harness.press(Key::Enter);
    let o = harness.observe();
    assert!(
        o.consumed,
        "step 5 (Enter fires the highlighted item and closes): must be consumed, got {o:?}"
    );
    assert!(!o.open, "step 5: menu must close on confirm, got {o:?}");
    assert_eq!(
        o.fired,
        vec![2],
        "step 5: expected item 2 to fire exactly once (observed through the menu's own \
         on_select callback, not inferred from the key that closed it), got {o:?}"
    );
    assert_eq!(
        o.focus,
        MenuFocus::Trigger,
        "step 5: expected focus back on the trigger, got {o:?}"
    );

    harness.press(Key::Enter);
    let o = harness.observe();
    assert!(o.open, "step 6 (reopen): menu must reopen, got {o:?}");
    assert_eq!(
        o.highlighted,
        Some(2),
        "step 6: expected item 2 highlighted again (re-highlighted, not restarted at the \
         fixture's default item 0), got {o:?}"
    );

    harness.press(Key::Escape);
    let o = harness.observe();
    assert!(
        o.consumed,
        "step 7 (Escape closes without firing): must be consumed, got {o:?}"
    );
    assert!(!o.open, "step 7: menu must close on Escape, got {o:?}");
    assert_eq!(
        o.fired,
        vec![2],
        "step 7: Escape must not fire anything new, got {o:?}"
    );
    assert_eq!(
        o.focus,
        MenuFocus::Trigger,
        "step 7: expected focus back on the trigger after Escape, got {o:?}"
    );

    harness.press(Key::Enter);
    let o = harness.observe();
    assert!(
        o.open,
        "step 8 (reopen before testing Tab): menu must reopen, got {o:?}"
    );

    harness.press(Key::Tab);
    let o = harness.observe();
    // Unlike every key above, Tab must NOT be consumed: a non-modal
    // entry doesn't trap it the way a dialog's own Tab focus trap does
    // — it dismisses instead, and the host's own native Tab-focus-
    // traversal must still run immediately afterward, same as
    // `InputRouter::decide_tab_press` already does for the wgpu
    // backend once a dismissed non-modal entry leaves nothing above it.
    assert!(
        !o.consumed,
        "step 9 (Tab dismisses without trapping focus): Tab must NOT be \
         consumed, got {o:?}"
    );
    assert!(!o.open, "step 9: menu must close on Tab, got {o:?}");
    assert_eq!(
        o.fired,
        vec![2],
        "step 9: Tab must not fire anything, got {o:?}"
    );
    assert_eq!(
        o.focus,
        MenuFocus::Trigger,
        "step 9: expected focus back on the trigger after Tab, got {o:?}"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Point, Rect, Size};
    use crate::headless::{Combobox, Dropdown, Select};
    use crate::overlay::{OverlayBinding, OverlayMenu, OverlayStack};
    use mikui_runtime::NodeId;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn rect() -> Rect {
        Rect::new(Point::new(0.0, 0.0), Size::new(120.0, 24.0))
    }

    fn trigger() -> NodeId {
        NodeId::from_raw(99, 0)
    }

    /// Reference harness, built directly on a headless `Dropdown`/
    /// `Select`/`Combobox` plus a real [`OverlayStack`]/[`OverlayBinding`]
    /// — no backend at all — proves the script itself is correct (and
    /// stays green) independent of any wgpu/web/console integration, for
    /// every composed menu the fixture doc promises it covers. Uses the
    /// exact same `OverlayBinding::handle_key` every backend's own
    /// sync-glue module does, rather than a hand-rolled Escape branch, so
    /// this harness exercises the real shared mechanism too. `fired`
    /// comes from the menu's own real `on_select` callback
    /// (`harness_for`'s caller wires it up), never inferred here from
    /// which key closed the menu.
    struct ReferenceHarness<M> {
        stack: OverlayStack,
        binding: OverlayBinding,
        menu: M,
        fired: Rc<RefCell<Vec<usize>>>,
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
            self.focus = match outcome.refocus {
                Some(returned_trigger) => {
                    assert_eq!(
                        returned_trigger,
                        trigger(),
                        "handle_key returned a trigger other than the one this fixture opened with"
                    );
                    MenuFocus::Trigger
                }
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
                fired: self.fired.borrow().clone(),
                focus: self.focus,
                consumed: self.consumed,
            }
        }
    }

    fn harness<M>(menu: M, fired: Rc<RefCell<Vec<usize>>>) -> ReferenceHarness<M> {
        ReferenceHarness {
            stack: OverlayStack::new(),
            binding: OverlayBinding::new(NodeId::from_raw(100, 0), trigger()),
            menu,
            fired,
            focus: MenuFocus::Trigger,
            consumed: false,
        }
    }

    #[test]
    fn reference_dropdown_passes_the_shared_script() {
        let fired = Rc::new(RefCell::new(Vec::new()));
        let fired_for_menu = Rc::clone(&fired);
        let menu = Dropdown::builder()
            .item("First")
            .item_disabled("Second")
            .item("Third")
            .on_select(move |index| fired_for_menu.borrow_mut().push(index))
            .build();
        run_menu_conformance(&mut harness(menu, fired));
    }

    #[test]
    fn reference_select_passes_the_shared_script() {
        let fired = Rc::new(RefCell::new(Vec::new()));
        let fired_for_menu = Rc::clone(&fired);
        let menu = Select::builder()
            .item("First")
            .item_disabled("Second")
            .item("Third")
            .on_select(move |index| fired_for_menu.borrow_mut().push(index))
            .build();
        run_menu_conformance(&mut harness(menu, fired));
    }

    #[test]
    fn reference_combobox_passes_the_shared_script() {
        let fired = Rc::new(RefCell::new(Vec::new()));
        let fired_for_menu = Rc::clone(&fired);
        let menu = Combobox::builder()
            .item("First")
            .item_disabled("Second")
            .item("Third")
            .on_select(move |index| fired_for_menu.borrow_mut().push(index))
            .build();
        run_menu_conformance(&mut harness(menu, fired));
    }
}
