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
//! surface has no reason to know about, same reason `mikui-wgpu` keeps
//! its own analog (`input_router`/`components::overlay_binding`) as
//! dedicated modules rather than folding them into its own `components`.

use crossterm::event::KeyCode;
use mikui_core::input::Key;

/// Maps a `crossterm` key code into the shared [`Key`] vocabulary —
/// `None` for a key this contract has no opinion on, the same selective
/// mapping `mikui-wgpu::input_router` does from
/// `winit::keyboard::PhysicalKey`.
pub fn to_core_key(code: KeyCode) -> Option<Key> {
    match code {
        KeyCode::Enter => Some(Key::Enter),
        KeyCode::Esc => Some(Key::Escape),
        KeyCode::Tab => Some(Key::Tab),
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
    use mikui_core::overlay::{OverlayBinding, OverlayMenu, OverlayStack};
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

    /// Console's analog of `mikui-wgpu`'s `DropdownHarness` test — the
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
    /// `mikui-wgpu`'s own conformance test states.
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
            let key = to_core_key(to_crossterm(&key))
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
