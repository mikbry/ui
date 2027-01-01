use mikui::{Bubble, BubbleVariant, MessageAlign, View};

pub fn alignment() -> View {
    const START: &str = "This bubble is aligned to the start. This is the default alignment.";
    const END: &str = "This bubble is aligned to the end. Use this for user messages.";
    View::new()
        .class("flex w-full max-w-96 flex-col py-12 gap-8")
        .child(Bubble::new(START).rhea().variant(BubbleVariant::Muted))
        .child(
            Bubble::new(END)
                .rhea()
                .variant(BubbleVariant::Default)
                .align(MessageAlign::End),
        )
}
