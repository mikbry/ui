//! Single key and the two chords from the pinned new-york-v4 kbd-demo.
use mikui_core::components::{Kbd, KbdGroup, View};

pub fn recipe() -> View {
    View::new()
        .class("flex flex-col items-center gap-4")
        .child(Kbd::new("Enter"))
        .child(KbdGroup::new().key("⌘").key("⇧").key("⌥").key("⌃"))
        .child(KbdGroup::new().key("Ctrl").key("B").separator("+"))
}
