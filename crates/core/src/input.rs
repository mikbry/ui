//! Backend-agnostic input events.
//!
//! Each backend translates its native event stream (DOM events, crossterm
//! `KeyEvent`, winit window events, ...) into the shared [`InputEvent`]
//! contract before dispatching to headless components. This keeps event
//! handling code in headless components independent of any backend.

/// A discrete, host-owned navigation action (#203).
///
/// Hosts own device discovery, bindings, dead zones, repeat timing and input
/// ownership. Dispatch only to the active focus scope, using its existing
/// ordering, disabled-item filtering, activation and focus indicator. These
/// are sequential actions, not a spatial nearest-neighbor policy.
///
/// This vocabulary does not synthesize keyboard events or text. In particular,
/// activating an editable control must ask the host for its platform keyboard;
/// it must not insert an Enter character into the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationIntent {
    Next,
    Previous,
    Activate,
    Back,
}

impl NavigationIntent {
    /// Adapt to an existing vertical headless menu's logical-key contract.
    ///
    /// The host handles Escape for dismissal. General control traversal should
    /// use its existing Tab order instead; this adapter is menu-specific.
    pub fn menu_key(self) -> Key {
        match self {
            Self::Next => Key::Down,
            Self::Previous => Key::Up,
            Self::Activate => Key::Enter,
            Self::Back => Key::Escape,
        }
    }
}

/// A target for host-forwarded navigation, analogous to the input router.
///
/// The host selects the active scope before dispatch and must not also send a
/// consumed intent to gameplay. Implementations reuse their existing ordering,
/// activation and rendering state; they do not read controller hardware.
pub trait NavigationDelegate {
    fn navigate(&mut self, intent: NavigationIntent) -> Routed;
}

/// A logical key in the shared event model.
///
/// Backends are expected to map their raw key codes into these variants.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Key {
    Char(char),
    Enter,
    Space,
    Tab,
    Escape,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Other(String),
}

impl Key {
    /// Whether this key triggers activation (Enter or Space).
    ///
    /// `Key::Char(' ')` counts too, not only the dedicated `Key::Space`
    /// variant (review, this round): [`Key::as_str`]/[`Key::as_str_in`]
    /// already map both to the identical `" "` a headless component's
    /// own `handle_key_down` keys its activation check off of — a
    /// caller that happens to produce `Char(' ')` for a literal
    /// spacebar press (rather than the named variant) already
    /// activates the menu exactly like `Space` does from the
    /// component's own point of view; `is_activation` disagreeing with
    /// that is what let a caller relying on it (not the headless
    /// state's own callback) silently miss the selection.
    pub fn is_activation(&self) -> bool {
        matches!(self, Key::Enter | Key::Space | Key::Char(' '))
    }

    /// Logical string identifier used by headless components that already
    /// expose `&str`-based handlers.
    ///
    /// Returns `Some(&str)` for every named key, for printable ASCII chars,
    /// and for `'\n'` / `'\t'`. Returns `None` for `Char(c)` when `c` is
    /// outside that set — non-ASCII or control characters do not have a
    /// stable static representation, and callers must handle that case
    /// explicitly rather than receive a misleading empty string.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Key::Char(c) => char_as_str(*c),
            Key::Enter => Some("Enter"),
            Key::Space => Some(" "),
            Key::Tab => Some("Tab"),
            Key::Escape => Some("Escape"),
            Key::Backspace => Some("Backspace"),
            Key::Delete => Some("Delete"),
            Key::Left => Some("ArrowLeft"),
            Key::Right => Some("ArrowRight"),
            Key::Up => Some("ArrowUp"),
            Key::Down => Some("ArrowDown"),
            Key::Home => Some("Home"),
            Key::End => Some("End"),
            Key::PageUp => Some("PageUp"),
            Key::PageDown => Some("PageDown"),
            Key::Other(s) => Some(s.as_str()),
        }
    }

    /// Like [`Key::as_str`], but represents *every* `Char`, not just the
    /// printable-ASCII/`\n`/`\t` subset — `as_str` returns `&'static str`,
    /// which rules out encoding an arbitrary `char` without allocating;
    /// this borrows from `buf` instead, which the caller owns, so no
    /// allocation is needed here either. A caller forwarding a typed
    /// character into a headless component's own `&str`-based
    /// `handle_key_down` (where silently skipping a non-ASCII char would
    /// drop it from the user's input entirely) should call this instead
    /// of `as_str`.
    pub fn as_str_in<'a>(&'a self, buf: &'a mut [u8; 4]) -> Option<&'a str> {
        match self {
            Key::Char(c) => Some(c.encode_utf8(buf)),
            other => other.as_str(),
        }
    }
}

// Printable ASCII chars (0x20..=0x7e), one byte each. Indexing a `&'static
// str` by a single-byte ASCII range yields a `&'static str`, so we can hand
// out a static slice without allocating.
const PRINTABLE_ASCII: &str =
    " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~";

fn char_as_str(c: char) -> Option<&'static str> {
    match c {
        '\n' => Some("\n"),
        '\t' => Some("\t"),
        c if (' '..='~').contains(&c) => {
            let idx = (c as u8 - b' ') as usize;
            Some(&PRINTABLE_ASCII[idx..idx + 1])
        }
        _ => None,
    }
}

/// Pointer / mouse button identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PointerButton {
    Primary,
    Secondary,
    Middle,
}

/// Shared input event. Backends emit these; headless components consume them.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum InputEvent {
    KeyDown(Key),
    KeyUp(Key),
    PointerDown(PointerButton),
    PointerUp(PointerButton),
    Focus,
    Blur,
}

/// Outcome of routing one host-forwarded event through mikui's input router.
///
/// An embedding host (e.g. a `wgpu` game forwarding `winit` events into
/// mikui, per the embedding contract tracked at #173/#176) needs a per-event
/// answer to "did mikui want this?" so it knows whether to also feed the
/// event to its own gameplay input (movement, camera look, hotkeys, ...).
/// `Routed` is that answer. Each backend's concrete router (hit-testing,
/// pointer capture, keyboard focus) decides the value; this type is just
/// the shared vocabulary so every backend's router speaks the same
/// consumed/not-consumed contract.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Routed {
    /// mikui consumed the event. The host must not also act on it — e.g. a
    /// click that landed on a HUD button, or a key swallowed by a focused
    /// text field.
    Consumed,
    /// mikui had no interest in the event. The host's own input layer is
    /// free to process it as usual. The default: absent any other signal,
    /// an event is the host's.
    #[default]
    Ignored,
}

impl Routed {
    /// Build a `Routed` from a boolean "did mikui want this" predicate.
    /// Lets callers write `Routed::from_consumed(hit.is_some())` instead of
    /// a manual `if`.
    pub fn from_consumed(consumed: bool) -> Self {
        if consumed {
            Routed::Consumed
        } else {
            Routed::Ignored
        }
    }

    pub fn is_consumed(self) -> bool {
        matches!(self, Routed::Consumed)
    }

    pub fn is_ignored(self) -> bool {
        matches!(self, Routed::Ignored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_intents_reuse_menu_order_disabled_filter_and_activation() {
        use crate::headless::MenuList;
        use std::{cell::Cell, rc::Rc};

        let activated = Rc::new(Cell::new(None));
        let output = activated.clone();
        let mut menu = MenuList::builder()
            .item("first")
            .item_disabled("disabled")
            .item("last")
            .on_select(move |index| output.set(Some(index)))
            .build();
        for (intent, expected) in [
            (NavigationIntent::Next, 2),
            (NavigationIntent::Next, 0),
            (NavigationIntent::Previous, 2),
            (NavigationIntent::Activate, 2),
            (NavigationIntent::Back, 2),
        ] {
            let routed = menu.navigate(intent);
            assert_eq!(routed.is_consumed(), intent != NavigationIntent::Back);
            assert!(menu.is_selected(expected));
        }
        assert_eq!(activated.get(), Some(2));
        assert_eq!(NavigationIntent::Back.menu_key(), Key::Escape);
        for mut unavailable in [
            MenuList::builder().build(),
            MenuList::builder().item_disabled("disabled").build(),
        ] {
            for intent in [
                NavigationIntent::Next,
                NavigationIntent::Previous,
                NavigationIntent::Activate,
                NavigationIntent::Back,
            ] {
                assert_eq!(unavailable.navigate(intent), Routed::Ignored);
            }
        }
    }

    #[test]
    fn navigation_intents_ignore_an_all_disabled_menu_with_explicit_selection() {
        use crate::headless::MenuList;
        use std::{cell::Cell, rc::Rc};

        let activated = Rc::new(Cell::new(None));
        let output = activated.clone();
        let mut menu = MenuList::builder()
            .item_disabled("resume")
            .item_disabled("load")
            .on_select(move |index| output.set(Some(index)))
            .build();
        menu.select_index(0);
        assert_eq!(menu.selected_index(), Some(0));

        for intent in [
            NavigationIntent::Activate,
            NavigationIntent::Next,
            NavigationIntent::Previous,
            NavigationIntent::Back,
        ] {
            let routed = menu.navigate(intent);
            assert!(routed.is_ignored(), "host fallback blocked for {intent:?}");
            assert_eq!(menu.selected_index(), Some(0));
            assert_eq!(activated.get(), None);
        }
    }

    #[test]
    fn navigation_intents_recover_from_a_disabled_selection_in_a_mixed_menu() {
        use crate::headless::MenuList;
        use std::{cell::Cell, rc::Rc};

        for (start, intent, target) in [
            (0, NavigationIntent::Next, 1),
            (0, NavigationIntent::Previous, 3),
            (2, NavigationIntent::Next, 3),
            (2, NavigationIntent::Previous, 1),
            (4, NavigationIntent::Next, 1),
            (4, NavigationIntent::Previous, 3),
        ] {
            let activated = Rc::new(Cell::new(None));
            let output = activated.clone();
            let mut menu = MenuList::builder()
                .item_disabled("leading disabled")
                .item("first")
                .item_disabled("middle disabled")
                .item("last")
                .item_disabled("trailing disabled")
                .on_select(move |index| output.set(Some(index)))
                .build();

            // Explicit selection remains supported, including disabled rows.
            menu.select_index(start);
            assert_eq!(menu.navigate(NavigationIntent::Activate), Routed::Ignored);
            assert_eq!(menu.navigate(NavigationIntent::Back), Routed::Ignored);
            assert_eq!(menu.selected_index(), Some(start));
            assert_eq!(activated.get(), None);

            assert_eq!(menu.navigate(intent), Routed::Consumed);
            assert_eq!(menu.selected_index(), Some(target));
            assert_eq!(activated.get(), None);
            assert_eq!(menu.navigate(NavigationIntent::Activate), Routed::Consumed);
            assert_eq!(activated.get(), Some(target));
            assert_eq!(menu.navigate(NavigationIntent::Back), Routed::Ignored);
            assert_eq!(menu.selected_index(), Some(target));
        }
    }

    #[test]
    fn enter_and_space_are_activation_keys() {
        assert!(Key::Enter.is_activation());
        assert!(Key::Space.is_activation());
        assert!(!Key::Tab.is_activation());
        assert!(!Key::Char('a').is_activation());
    }

    #[test]
    fn a_literal_space_character_is_an_activation_key_too() {
        // Review, this round: `Key::Char(' ')` maps to the exact same
        // `" "` string `Key::Space` does — a headless component's own
        // `handle_key_down` can't tell them apart — so a caller relying
        // on `is_activation()` to decide whether a key counts as a
        // confirm must not disagree with that just because it arrived
        // as a typed character instead of the dedicated named key.
        assert!(Key::Char(' ').is_activation());
    }

    #[test]
    fn key_as_str_matches_headless_expectations() {
        // Headless components key off the literal " " and "Enter" strings.
        assert_eq!(Key::Space.as_str(), Some(" "));
        assert_eq!(Key::Enter.as_str(), Some("Enter"));
    }

    #[test]
    fn printable_ascii_chars_round_trip_through_as_str() {
        assert_eq!(Key::Char('a').as_str(), Some("a"));
        assert_eq!(Key::Char('Z').as_str(), Some("Z"));
        assert_eq!(Key::Char('5').as_str(), Some("5"));
        assert_eq!(Key::Char(' ').as_str(), Some(" "));
        assert_eq!(Key::Char('~').as_str(), Some("~"));
    }

    #[test]
    fn newline_and_tab_chars_are_supported() {
        assert_eq!(Key::Char('\n').as_str(), Some("\n"));
        assert_eq!(Key::Char('\t').as_str(), Some("\t"));
    }

    #[test]
    fn non_ascii_and_control_chars_return_none_instead_of_lying() {
        // Previously these returned "" — a silent empty string that callers
        // could not distinguish from a legitimate result.
        assert_eq!(Key::Char('é').as_str(), None);
        assert_eq!(Key::Char('🦀').as_str(), None);
        assert_eq!(Key::Char('\x07').as_str(), None); // bell
        assert_eq!(Key::Char('\x1b').as_str(), None); // escape
    }

    #[test]
    fn routed_from_consumed_round_trips() {
        assert_eq!(Routed::from_consumed(true), Routed::Consumed);
        assert_eq!(Routed::from_consumed(false), Routed::Ignored);
    }

    #[test]
    fn routed_predicates_agree_with_the_variant() {
        assert!(Routed::Consumed.is_consumed());
        assert!(!Routed::Consumed.is_ignored());
        assert!(Routed::Ignored.is_ignored());
        assert!(!Routed::Ignored.is_consumed());
    }
}
