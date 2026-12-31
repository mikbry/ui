use mikui::{Bubble, BubbleGroup, BubbleVariant, MessageAlign, ReactionSide, View};

pub fn group() -> View {
    const DIFF: &str =
        "Want me to diff yesterday's you against today's you? It's a bit embarrassing.";
    View::new()
        .class("flex w-full max-w-96 flex-col py-12 gap-8")
        .child(
            Bubble::new("Can you tell me what's the issue?")
                .rhea()
                .variant(BubbleVariant::Muted),
        )
        .child(
            BubbleGroup::new()
                .child(
                    Bubble::new("You tell me!")
                        .rhea()
                        .variant(BubbleVariant::Default)
                        .align(MessageAlign::End),
                )
                .child(
                    Bubble::new("It worked yesterday. You broke it!")
                        .rhea()
                        .variant(BubbleVariant::Default)
                        .align(MessageAlign::End),
                )
                .child(
                    Bubble::new("Find the bug and fix it.")
                        .rhea()
                        .variant(BubbleVariant::Default)
                        .align(MessageAlign::End)
                        .reactions_at("👀", ReactionSide::Bottom, MessageAlign::Start),
                ),
        )
        .child(Bubble::new(DIFF).rhea().variant(BubbleVariant::Muted))
}
