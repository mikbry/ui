use mikui::{Bubble, BubbleVariant, MessageAlign, Text, View};

pub fn variants() -> View {
    const MUTED: &str = "This one is muted. It uses a lower emphasis color for the chat bubble.";
    const TINTED: &str =
        "This one is tinted. The tint is a softer color derived from the primary color.";
    const GHOST: &str = concat!(
        "Ghost bubbles work for assistant text, <strong>markdown</strong>, and other content that should not be framed.<br><br>",
        "This is perfect for assistant messages that should not have a frame and can take the full width of the container. You can also render <code>code</code> in it.<br><br>",
        "Ghost bubbles are full width and can take the full width of the container."
    );
    View::new()
        .class("flex w-full max-w-96 flex-col py-12 gap-12")
        .child(
            Bubble::new("This is the default primary bubble.")
                .rhea()
                .variant(BubbleVariant::Default),
        )
        .child(
            Bubble::new("This is the secondary variant.")
                .rhea()
                .variant(BubbleVariant::Secondary)
                .align(MessageAlign::End),
        )
        .child(
            Bubble::new(MUTED)
                .rhea()
                .variant(BubbleVariant::Muted)
                .reactions("👍"),
        )
        .child(
            Bubble::new(TINTED)
                .rhea()
                .variant(BubbleVariant::Tinted)
                .align(MessageAlign::End),
        )
        .child(
            Bubble::new("We can also use an outlined variant.")
                .rhea()
                .variant(BubbleVariant::Outline),
        )
        .child(
            Bubble::new("Or a destructive variant with a reaction.")
                .rhea()
                .variant(BubbleVariant::Destructive)
                .align(MessageAlign::End)
                .reactions("🔥"),
        )
        .child(
            Bubble::new("")
                .rhea()
                .variant(BubbleVariant::Ghost)
                .content(Text::from_markup(GHOST).class("text-sm leading-relaxed")),
        )
}
