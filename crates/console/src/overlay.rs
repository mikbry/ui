//! Console-side piece of the shared overlay contract (#271):
//! [`to_core_key`] maps a `crossterm` key code into
//! [`mikui_core::input::Key`]. The sync glue itself —
//! [`mikui_core::overlay::OverlayBinding`] keeping a headless overlay
//! component's `PopoverState` and its
//! [`mikui_core::overlay::OverlayStack`] entry in sync — lives in
//! `mikui-core` now, shared with `mikui-web`'s own analog module rather
//! than duplicated per backend; console has no `InputRouter`-equivalent
//! making dismissal decisions on its own between events, so the shared,
//! caller-drives-everything shape fits it directly.
//!
//! Not one of the five modules [`crate`]'s own doc comment lists
//! ([`crate::app`]/[`crate::renderer`]/[`crate::components`]/
//! [`crate::high_level`]/[`crate::prelude`]) — those are the bridge
//! crate's uniform dispatch surface; this is new, internal plumbing that
//! surface has no reason to know about, same reason `mikui-graphics` keeps
//! its own analog (`input_router`/`components::overlay_binding`) as
//! dedicated modules rather than folding them into its own `components`.

use crossterm::event::KeyCode;
use mikui_core::input::Key;

/// Maps a `crossterm` key code into the shared [`Key`] vocabulary —
/// `None` for a key this contract has no opinion on, the same selective
/// mapping `mikui-graphics::input_router` does from
/// `winit::keyboard::PhysicalKey`.
pub fn to_core_key(code: KeyCode) -> Option<Key> {
    match code {
        KeyCode::Enter => Some(Key::Enter),
        KeyCode::Esc => Some(Key::Escape),
        // `BackTab` is crossterm's own name for Shift+Tab — mapped onto
        // the same `Key::Tab` `OverlayBinding::handle_key` dismisses on,
        // not a separate variant: the shared `Key` vocabulary has no
        // Shift modifier of its own, so backward traversal and forward
        // traversal both only ever need "is this entry's turn to
        // dismiss on Tab", never "which direction". Mapping it alongside
        // `Tab` doesn't touch `Mikui::run`'s own, unrelated
        // `KeyCode::Tab`/`KeyCode::BackTab` arms (scroll-area focus
        // cycling, see their own doc) — those read the raw crossterm
        // event directly, never through this function.
        KeyCode::Tab | KeyCode::BackTab => Some(Key::Tab),
        KeyCode::Up => Some(Key::Up),
        KeyCode::Down => Some(Key::Down),
        KeyCode::Left => Some(Key::Left),
        KeyCode::Right => Some(Key::Right),
        KeyCode::Backspace => Some(Key::Backspace),
        KeyCode::Delete => Some(Key::Delete),
        KeyCode::Home => Some(Key::Home),
        KeyCode::End => Some(Key::End),
        KeyCode::PageUp => Some(Key::PageUp),
        KeyCode::PageDown => Some(Key::PageDown),
        KeyCode::Char(' ') => Some(Key::Space),
        KeyCode::Char(c) => Some(Key::Char(c)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::geometry::{Point, Rect, Size};
    use mikui_core::headless::{Combobox, Dropdown, Select};
    use mikui_core::menu_conformance::{
        run_menu_conformance, MenuFocus, MenuHarness, MenuObservation,
    };
    use mikui_core::overlay::{DismissOn, OverlayBinding, OverlayEntry, OverlayMenu, OverlayStack};
    use mikui_runtime::NodeId;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn rect() -> Rect {
        Rect::new(Point::new(0.0, 0.0), Size::new(20.0, 3.0))
    }

    fn trigger() -> NodeId {
        NodeId::from_raw(99, 0)
    }

    #[test]
    fn to_core_key_maps_every_key_the_conformance_script_sends() {
        assert_eq!(to_core_key(KeyCode::Enter), Some(Key::Enter));
        assert_eq!(to_core_key(KeyCode::Down), Some(Key::Down));
        assert_eq!(to_core_key(KeyCode::Esc), Some(Key::Escape));
        assert_eq!(to_core_key(KeyCode::Tab), Some(Key::Tab));
    }

    #[test]
    fn to_core_key_maps_back_tab_onto_the_same_dismissal_key_as_tab() {
        assert_eq!(to_core_key(KeyCode::BackTab), Some(Key::Tab));
    }

    #[test]
    fn tab_and_back_tab_reach_the_same_dismissal_path_across_five_scenarios() {
        // Table-driven coverage across every scenario this layer can
        // express. Unlike `mikui-graphics`'s own `InputRouter`, this
        // simpler, caller-drives-everything binding has no
        // Tab-cycling-*direction* concept of its own — `Key` carries no
        // Shift modifier at all — so "Tab" and "Shift+Tab" here can only
        // ever mean "the same dismissal decision, reached through either
        // crossterm key code".
        let dialog_trigger = NodeId::from_raw(50, 0);
        let popover_trigger = NodeId::from_raw(60, 0);
        let popover2_trigger = NodeId::from_raw(70, 0);

        enum Scenario {
            PopoverInsideDialog,
            NestedPopovers,
            ModalDialogAlone,
            FocusLossPrimitive,
            NonModalOptedOut,
        }

        for scenario in [
            Scenario::PopoverInsideDialog,
            Scenario::NestedPopovers,
            Scenario::ModalDialogAlone,
            Scenario::FocusLossPrimitive,
            Scenario::NonModalOptedOut,
        ] {
            for key_code in [KeyCode::Tab, KeyCode::BackTab] {
                let key = to_core_key(key_code).expect("Tab and BackTab must both map to a Key");

                match scenario {
                    Scenario::PopoverInsideDialog => {
                        // `Key` carries no Shift modifier of its own
                        // (this scenario's own loop already covers
                        // "both directions" the only way this layer
                        // can: Tab and BackTab both mapping onto the
                        // same `Key::Tab`).
                        let mut stack = OverlayStack::new();
                        stack.push(OverlayEntry {
                            node: NodeId::from_raw(1, 0),
                            rect: rect(),
                            owned: vec![],
                            dismiss: DismissOn::modal(),
                            modal: true,
                            trigger: None,
                        });
                        let binding = OverlayBinding::new(NodeId::from_raw(2, 0), popover_trigger);
                        let mut menu = Dropdown::builder().item("x").build();
                        binding.open(&mut stack, &mut menu, rect(), vec![]);

                        let outcome = binding.handle_key(&mut stack, &mut menu, key);
                        assert!(!menu.is_open(), "{key_code:?}: popover must close");
                        assert!(
                            outcome.consumed,
                            "{key_code:?}: dismissing the popover exposes the dialog's own \
                             modal — Tab must not leak past it, so it stays consumed even \
                             though the popover closed"
                        );
                        assert_eq!(
                            outcome.refocus,
                            Some(popover_trigger),
                            "{key_code:?}: still lands on the popover's own trigger, inside \
                             the dialog — the same place Escape's own dismissal sends it"
                        );
                        assert_eq!(stack.len(), 1, "the dialog's own entry must survive");
                    }
                    Scenario::NestedPopovers => {
                        // Guard for the fix above: no modal anywhere in
                        // this stack, so dismissing either popover must
                        // still leave Tab unconsumed — the new
                        // `has_modal()` check only changes anything when
                        // one actually survives the pop.
                        let mut stack = OverlayStack::new();
                        let lower = OverlayBinding::new(NodeId::from_raw(1, 0), popover_trigger);
                        let upper = OverlayBinding::new(NodeId::from_raw(2, 0), popover2_trigger);
                        let mut lower_menu = Dropdown::builder().item("x").build();
                        let mut upper_menu = Dropdown::builder().item("x").build();
                        lower.open(&mut stack, &mut lower_menu, rect(), vec![]);
                        upper.open(&mut stack, &mut upper_menu, rect(), vec![]);

                        let upper_outcome =
                            upper.handle_key(&mut stack, &mut upper_menu, key.clone());
                        assert!(
                            !upper_menu.is_open(),
                            "{key_code:?}: upper popover must close first"
                        );
                        assert!(
                            !upper_outcome.consumed,
                            "{key_code:?}: Tab must not be consumed once it dismisses"
                        );
                        assert_eq!(upper_outcome.refocus, Some(popover2_trigger));
                        assert_eq!(stack.len(), 1);

                        let lower_outcome = lower.handle_key(&mut stack, &mut lower_menu, key);
                        assert!(
                            !lower_menu.is_open(),
                            "{key_code:?}: lower popover must close once it's topmost"
                        );
                        assert!(
                            !lower_outcome.consumed,
                            "{key_code:?}: Tab must not be consumed once it dismisses"
                        );
                        assert_eq!(lower_outcome.refocus, Some(popover_trigger));
                        assert_eq!(stack.len(), 0);
                    }
                    Scenario::ModalDialogAlone => {
                        let mut stack = OverlayStack::new();
                        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), dialog_trigger);
                        let mut menu = Dropdown::builder().item("x").build();
                        menu.open();
                        stack.push(OverlayEntry {
                            node: NodeId::from_raw(1, 0),
                            rect: rect(),
                            owned: vec![],
                            dismiss: DismissOn::modal(),
                            modal: true,
                            trigger: None,
                        });

                        let outcome = binding.handle_key(&mut stack, &mut menu, key);
                        assert!(
                            menu.is_open(),
                            "{key_code:?}: a modal entry's own Tab trap must never dismiss on Tab"
                        );
                        assert!(
                            outcome.consumed,
                            "{key_code:?}: still consumed — the entry owns the key, it just \
                             has no reaction"
                        );
                        assert_eq!(stack.len(), 1);
                    }
                    Scenario::FocusLossPrimitive => {
                        let mut stack = OverlayStack::new();
                        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), popover_trigger);
                        let mut menu = Dropdown::builder().item("x").build();
                        binding.open(&mut stack, &mut menu, rect(), vec![]);

                        // `OverlayStack::focus_loss_dismisses` is the
                        // primitive a host's own focus-loss handler
                        // checks before acting — `OverlayBinding` has no
                        // focus-loss method of its own at this layer
                        // (`examples/host-embed-wgpu`'s `ComposedDemo::
                        // dismiss_on_focus_lost` does the identical two
                        // calls below directly against its own stack,
                        // for the same reason: this binding only ever
                        // reacts to keys).
                        assert!(stack.focus_loss_dismisses(None));
                        stack.pop();
                        menu.close();

                        // The real interaction this row exists to prove:
                        // once focus loss has already closed this entry,
                        // a *later* Tab or BackTab must find nothing of
                        // its own left to react to, not double-pop an
                        // already-empty stack or wrongly report it
                        // consumed the key.
                        let outcome = binding.handle_key(&mut stack, &mut menu, key);
                        assert!(
                            !outcome.consumed,
                            "{key_code:?}: nothing of this binding's is left to react to \
                             after focus loss already closed it"
                        );
                        assert_eq!(
                            stack.len(),
                            0,
                            "{key_code:?}: must not touch the now-empty stack"
                        );
                    }
                    Scenario::NonModalOptedOut => {
                        // The one case neither this entry's own `modal`
                        // nor `focus_loss_dismisses` says to trap or
                        // dismiss on: `DismissOn::none()` (not reachable
                        // through `OverlayBinding::open`, so pushed
                        // directly), non-modal, no modal anywhere else
                        // in the stack either.
                        let mut stack = OverlayStack::new();
                        let mut menu = Dropdown::builder().item("x").build();
                        menu.open();
                        stack.push(OverlayEntry {
                            node: NodeId::from_raw(1, 0),
                            rect: rect(),
                            owned: vec![],
                            dismiss: DismissOn::none(),
                            modal: false,
                            trigger: Some(popover_trigger),
                        });
                        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), popover_trigger);

                        let outcome = binding.handle_key(&mut stack, &mut menu, key);
                        assert!(
                            !outcome.consumed,
                            "{key_code:?}: opted out of dismissal, but not modal either \
                             — must reach native traversal, not be trapped"
                        );
                        assert!(
                            menu.is_open(),
                            "{key_code:?}: the entry stays open; it never asked to close"
                        );
                        assert_eq!(stack.len(), 1, "{key_code:?}: nothing was popped");
                    }
                }
            }
        }
    }

    /// The inverse of [`to_core_key`], for just the keys
    /// `run_menu_conformance`'s script ever sends — lets
    /// `ConsoleMenuHarness` round-trip a core `Key` through a real
    /// `crossterm::KeyCode` and back, so `to_core_key` itself is a
    /// participant in the conformance run rather than only covered by
    /// its own unit test above.
    fn to_crossterm(key: &Key) -> KeyCode {
        match key {
            Key::Enter => KeyCode::Enter,
            Key::Down => KeyCode::Down,
            Key::Escape => KeyCode::Esc,
            Key::Tab => KeyCode::Tab,
            other => panic!("menu conformance script sent an unexpected key: {other:?}"),
        }
    }

    /// Review (#271, this round): destructures a
    /// `crossterm::event::Event` the same way `Mikui::run()`'s own event
    /// loop does (`high_level.rs`'s `Event::Key(KeyEvent { code, .. })
    /// => match code { ... }`), rather than `ConsoleMenuHarness` calling
    /// [`to_core_key`] on a bare `KeyCode` it already has lying around.
    /// `console` has no production integration of this #271 contract
    /// into that loop yet — pending #601, `Dropdown`/`Select`/
    /// `Combobox` aren't a `NodeKind` it dispatches to — so this is
    /// test-only glue, same as [`to_crossterm`] above, but it is the one
    /// piece of "drive it through a real event, not a value the test
    /// picked by hand" console *can* exercise without that integration:
    /// unlike `mikui-web`'s own browser fixture (this round's other
    /// finding), there is no further "real" destination — no OS-level
    /// per-widget focus a terminal could report back — once the event
    /// itself has round-tripped.
    fn dispatch_console_event(event: crossterm::event::Event) -> Option<Key> {
        match event {
            crossterm::event::Event::Key(crossterm::event::KeyEvent { code, .. }) => {
                to_core_key(code)
            }
            _ => None,
        }
    }

    /// Console's analog of `mikui-graphics`'s `DropdownHarness` test — the
    /// real `OverlayStack` + `OverlayBinding` + a composed menu's wiring,
    /// driven through a `Key` -> `KeyCode` -> [`to_core_key`] round trip,
    /// satisfies the identical shared script, for every composed menu
    /// the fixture doc promises it covers. Thin on purpose: every
    /// decision (what a key does to the menu and the stack together)
    /// lives in `mikui_core::overlay::OverlayBinding` now, not here.
    /// Console has no live-loop integration for `Dropdown`/`Select`/
    /// `Combobox` yet — like every backend, it can't: none of the three
    /// are a `NodeKind` the tree walker (here, `components::walk_tree`)
    /// can produce a `Selectable` for — so this proves the contract at
    /// the level that's actually buildable today, the same boundary
    /// `mikui-graphics`'s own conformance test states.
    struct ConsoleMenuHarness<M> {
        stack: OverlayStack,
        binding: OverlayBinding,
        menu: M,
        rect: Rect,
        fired: Rc<RefCell<Vec<usize>>>,
        focus: MenuFocus,
        consumed: bool,
    }

    impl<M: OverlayMenu> MenuHarness for ConsoleMenuHarness<M> {
        fn press(&mut self, key: Key) {
            let event = crossterm::event::Event::Key(crossterm::event::KeyEvent::new(
                to_crossterm(&key),
                crossterm::event::KeyModifiers::NONE,
            ));
            let key = dispatch_console_event(event)
                .expect("to_core_key must round-trip every key this harness receives");

            if !self.menu.is_open() {
                if key.is_activation() {
                    self.binding
                        .open(&mut self.stack, &mut self.menu, self.rect, vec![]);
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

    fn harness<M>(menu: M, fired: Rc<RefCell<Vec<usize>>>) -> ConsoleMenuHarness<M> {
        ConsoleMenuHarness {
            stack: OverlayStack::new(),
            binding: OverlayBinding::new(NodeId::from_raw(100, 0), trigger()),
            menu,
            rect: rect(),
            fired,
            focus: MenuFocus::Trigger,
            consumed: false,
        }
    }

    #[test]
    fn dropdown_wired_through_overlay_stack_satisfies_the_shared_menu_conformance_script() {
        let fired = Rc::new(RefCell::new(Vec::new()));
        let fired_for_menu = Rc::clone(&fired);
        let dropdown = Dropdown::builder()
            .item("First")
            .item_disabled("Second")
            .item("Third")
            .on_select(move |index| fired_for_menu.borrow_mut().push(index))
            .build();
        run_menu_conformance(&mut harness(dropdown, fired));
    }

    #[test]
    fn select_wired_through_overlay_stack_satisfies_the_shared_menu_conformance_script() {
        let fired = Rc::new(RefCell::new(Vec::new()));
        let fired_for_menu = Rc::clone(&fired);
        let select = Select::builder()
            .item("First")
            .item_disabled("Second")
            .item("Third")
            .on_select(move |index| fired_for_menu.borrow_mut().push(index))
            .build();
        run_menu_conformance(&mut harness(select, fired));
    }

    #[test]
    fn combobox_wired_through_overlay_stack_satisfies_the_shared_menu_conformance_script() {
        let fired = Rc::new(RefCell::new(Vec::new()));
        let fired_for_menu = Rc::clone(&fired);
        let combobox = Combobox::builder()
            .item("First")
            .item_disabled("Second")
            .item("Third")
            .on_select(move |index| fired_for_menu.borrow_mut().push(index))
            .build();
        run_menu_conformance(&mut harness(combobox, fired));
    }
}
