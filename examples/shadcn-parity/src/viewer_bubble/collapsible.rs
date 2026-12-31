use mikui::{Bubble, BubbleVariant, Collapsible, MessageAlign, View};

pub fn collapsible() -> View {
    const REVIEW: &str = "The accessibility review found two focus states that were visually too subtle in dark mode.

I checked the dialog, menu, and drawer paths because each one renders focusable controls inside a layered surface.

The dialog and drawer are fine. The menu needs the hover and focus tokens split so keyboard focus stays visible when the pointer is not involved.

I also recommend keeping the change in the style file instead of the primitive so the other themes can choose their own focus treatment later.";
    View::new()
        .class("flex w-full max-w-96 flex-col py-12 gap-8")
        .child(
            Bubble::new("How can I help you today?")
                .rhea()
                .variant(BubbleVariant::Muted),
        )
        .child(
            Bubble::new("")
                .rhea()
                .variant(BubbleVariant::Muted)
                .align(MessageAlign::End)
                .content(
                    Collapsible::new("Show more")
                        .class("flex flex-col items-start")
                        .text_preview(REVIEW, 180, "Show less"),
                ),
        )
}
