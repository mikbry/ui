use mikui_core::components::{Button, Card, DirectionProvider, Text, View};
use mikui_core::headless::{ButtonVariant, TextVariant};
use mikui_core::layout::Direction;

pub fn direction_section() -> Card {
    Card::new()
        .class("p-6")
        .child(Text::new("Direction").variant(TextVariant::Heading2))
        .child(direction_preview())
}

/// A bilingual order review. The invoice reference stays LTR in both locales.
pub fn direction_preview() -> View {
    View::new()
        .class("flex flex-col gap-4")
        .child(order(Direction::Ltr, "LTR · Order 2048"))
        .child(order(Direction::Rtl, "RTL · طلب 2048"))
}

fn order(direction: Direction, heading: &'static str) -> DirectionProvider {
    let action = |label: &'static str, variant| {
        Button::new(label).variant(variant).on_press(move || {
            let message = format!("Order 2048 / {} / {label}", direction.as_str());
            #[cfg(all(feature = "web", target_arch = "wasm32"))]
            web_sys::console::log_1(&message.into());
            #[cfg(not(all(feature = "web", target_arch = "wasm32")))]
            println!("{message}");
        })
    };
    DirectionProvider::new()
        .direction(direction)
        .class("flex flex-col gap-3 p-4 border rounded-lg")
        .child(Text::new(heading).variant(TextVariant::Heading3))
        .child(
            View::new()
                .direction(Direction::Ltr)
                .class("flex justify-between gap-2")
                .child(Text::new("INV-2048"))
                .child(Text::new("EUR 72.00")),
        )
        .child(
            View::new()
                .class("flex flex-wrap justify-between gap-2")
                .child(action("Edit order", ButtonVariant::Outline))
                .child(action("Confirm", ButtonVariant::Primary)),
        )
}
