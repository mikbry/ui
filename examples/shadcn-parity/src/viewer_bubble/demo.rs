use mikui::{Bubble, BubbleGroup, BubbleVariant, MessageAlign, View};

pub fn demo() -> View {
    const GROUPED: &str =
        "I can group messages, switch sides, and keep the whole thread easy to scan.";
    const META: &str =
        "Yes. You are reading a demo that is demoing itself. Very meta. Very on-brand.";
    View::new()
        .class("flex w-full max-w-96 flex-col py-12 gap-8")
        .child(
            Bubble::new("Hey there! what's up?")
                .rhea()
                .variant(BubbleVariant::Default)
                .align(MessageAlign::End),
        )
        .child(
            BubbleGroup::new()
                .child(
                    Bubble::new("Hey! Want to see chat bubbles?")
                        .rhea()
                        .variant(BubbleVariant::Muted),
                )
                .child(
                    Bubble::new(GROUPED)
                        .rhea()
                        .variant(BubbleVariant::Muted)
                        .reactions("👍"),
                ),
        )
        .child(
            Bubble::new("Sure. Hit me with your best demo.")
                .rhea()
                .variant(BubbleVariant::Default)
                .align(MessageAlign::End),
        )
        .child(
            Bubble::new(META)
                .rhea()
                .variant(BubbleVariant::Muted)
                .reactions("👍 🔥 👀 +2"),
        )
}
