use mikui::{
    parse_svg, Bubble, BubbleVariant, Button, ButtonIconPosition, ButtonSize, ButtonVariant,
    MessageAlign, ReactionSide, Tooltip, View,
};

pub fn tooltip() -> View {
    // Icon "check": Lucide, ISC.
    const CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m20 6-11 11-5-5"/></svg>"#;
    View::new()
        .class("flex w-full max-w-96 flex-col py-12 gap-4")
        .child(
            Bubble::new("Did you remove the stale route?")
                .rhea()
                .variant(BubbleVariant::Secondary),
        )
        .child(
            Bubble::new("Yes, removed it from the registry.")
                .rhea()
                .variant(BubbleVariant::Default)
                .align(MessageAlign::End)
                .reaction_content(
                    Tooltip::new("Read on Jan 5, 2026 at 4:32 PM").trigger(
                        Button::new("")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::IconXs)
                            .accessible_name("Read receipt")
                            .icon(
                                ButtonIconPosition::Start,
                                parse_svg(CHECK).expect("a valid icon"),
                            ),
                    ),
                    ReactionSide::Bottom,
                    MessageAlign::End,
                ),
        )
}
