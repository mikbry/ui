//! Web-side piece of the shared overlay contract (#271):
//! [`from_dom_key_str`] maps a DOM `KeyboardEvent.key` string into
//! [`mikui_core::input::Key`] (the reverse of
//! [`mikui_core::input::Key::as_str`] — the two vocabularies already
//! agree, since `Key::as_str` was written to match the DOM's own
//! key-value naming in the first place). The sync glue itself —
//! [`mikui_core::overlay::OverlayBinding`] keeping a headless overlay
//! component's `PopoverState` and its
//! [`mikui_core::overlay::OverlayStack`] entry in sync — lives in
//! `mikui-core` now, shared with `mikui-console`'s own analog module
//! rather than duplicated per backend; nothing on the web side makes a
//! dismissal decision on its own between events the way
//! `mikui-graphics::InputRouter` does, so the shared, caller-drives-
//! everything shape fits it directly.
//!
//! Deliberately **not** gated on `target_arch = "wasm32"` or
//! `feature = "webgpu"`, unlike `crate::canvas` (which can't even
//! compile natively — see its own `#[cfg]`, and is absent from this very
//! doc build when both aren't on). That matters for #271 specifically:
//! `canvas.rs`'s own `#[cfg(test)] mod tests` is `wasm_bindgen_test`-only,
//! and per that module's own comment, no CI job test-compiles
//! `mikui-web --features webgpu` for wasm32 today — that suite isn't
//! even compile-checked by CI, let alone executed. This module stays
//! plain, native, `#[test]`-driven code instead, so its tests run for
//! real under CI's native `test (mikui-web)` leg. `canvas.rs` is the
//! eventual call site once `Dropdown`/`Select`/`Combobox` are promoted to
//! a `NodeKind` the walker can produce (#601, tracked separately) — this
//! module's `from_dom_key_str` is the piece it would call into, written
//! and proven now.
//!
//! Not one of the five modules [`crate`]'s own doc comment lists
//! ([`crate::app`]/[`crate::renderer`]/[`crate::components`]/
//! [`crate::high_level`]/[`crate::prelude`]) for the same reason
//! `mikui-console`'s own analog module isn't: that five-module shape is
//! the bridge crate's uniform dispatch surface, and this is internal
//! plumbing it has no reason to know about.

use mikui_core::input::Key;

/// Maps a DOM `KeyboardEvent.key` string into the shared [`Key`]
/// vocabulary — `None` for a key this contract has no opinion on, the
/// reverse of [`Key::as_str`].
pub fn from_dom_key_str(key: &str) -> Option<Key> {
    match key {
        "Enter" => Some(Key::Enter),
        " " => Some(Key::Space),
        "Tab" => Some(Key::Tab),
        "Escape" => Some(Key::Escape),
        "Backspace" => Some(Key::Backspace),
        "Delete" => Some(Key::Delete),
        "ArrowLeft" => Some(Key::Left),
        "ArrowRight" => Some(Key::Right),
        "ArrowUp" => Some(Key::Up),
        "ArrowDown" => Some(Key::Down),
        "Home" => Some(Key::Home),
        "End" => Some(Key::End),
        "PageUp" => Some(Key::PageUp),
        "PageDown" => Some(Key::PageDown),
        _ => {
            let mut chars = key.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Some(Key::Char(c)),
                _ => None,
            }
        }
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
        Rect::new(Point::new(0.0, 0.0), Size::new(160.0, 32.0))
    }

    fn trigger() -> NodeId {
        NodeId::from_raw(99, 0)
    }

    #[test]
    fn from_dom_key_str_maps_every_key_the_conformance_script_sends() {
        assert_eq!(from_dom_key_str("Enter"), Some(Key::Enter));
        assert_eq!(from_dom_key_str("ArrowDown"), Some(Key::Down));
        assert_eq!(from_dom_key_str("Escape"), Some(Key::Escape));
        assert_eq!(from_dom_key_str("Tab"), Some(Key::Tab));
    }

    #[test]
    fn from_dom_key_str_round_trips_through_key_as_str() {
        for key in [
            Key::Enter,
            Key::Space,
            Key::Tab,
            Key::Escape,
            Key::Backspace,
            Key::Delete,
            Key::Left,
            Key::Right,
            Key::Up,
            Key::Down,
            Key::Home,
            Key::End,
            Key::PageUp,
            Key::PageDown,
            Key::Char('a'),
        ] {
            let dom = key
                .as_str()
                .expect("every case here has a DOM string")
                .to_string();
            assert_eq!(from_dom_key_str(&dom), Some(key), "round-trip for {dom:?}");
        }
    }

    /// Web's analog of `mikui-graphics`'s `DropdownHarness` /
    /// `mikui-console`'s `ConsoleMenuHarness` test — the real
    /// `OverlayStack` + `OverlayBinding` + a composed menu's wiring,
    /// driven through a `Key` -> DOM string -> [`from_dom_key_str`]
    /// round trip, satisfies the identical shared script, for every
    /// composed menu the fixture doc promises it covers. Thin on
    /// purpose: every decision (what a key does to the menu and the
    /// stack together) lives in `mikui_core::overlay::OverlayBinding`
    /// now, not here. `canvas.rs` has no live render/dispatch path for
    /// `Dropdown`/`Select`/`Combobox` yet — like every backend, it can't
    /// — so this proves the contract at the level that's actually
    /// buildable today, run for real by CI (unlike `canvas.rs`'s own
    /// wasm-only suite).
    struct WebMenuHarness<M> {
        stack: OverlayStack,
        binding: OverlayBinding,
        menu: M,
        rect: Rect,
        fired: Rc<RefCell<Vec<usize>>>,
        focus: MenuFocus,
        consumed: bool,
    }

    impl<M: OverlayMenu> MenuHarness for WebMenuHarness<M> {
        fn press(&mut self, key: Key) {
            let dom = key
                .as_str()
                .expect("menu conformance script only ever sends keys with a DOM string");
            let key = from_dom_key_str(dom)
                .expect("from_dom_key_str must round-trip every key this harness receives");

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

    fn harness<M>(menu: M, fired: Rc<RefCell<Vec<usize>>>) -> WebMenuHarness<M> {
        WebMenuHarness {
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
