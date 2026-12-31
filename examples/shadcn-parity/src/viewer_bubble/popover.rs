use mikui::{
    parse_svg, Bubble, BubbleVariant, Button, ButtonIconPosition, ButtonSize, ButtonVariant,
    MessageAlign, Popover, ReactionSide, Text, View,
};

pub fn popover() -> View {
    // Icon "info": Lucide, ISC.
    const INFO: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4m0-4h.01"/></svg>"#;
    const DETAILS: &str = "ENOENT: no such file or directory, open pnpm-lock.yaml";
    View::new()
        .class("flex w-full max-w-96 flex-col py-12 gap-4")
        .child(
            Bubble::new("Run the build script.")
                .rhea()
                .variant(BubbleVariant::Default)
                .align(MessageAlign::End),
        )
        .child(
            Bubble::new("Failed to run the command.")
                .rhea()
                .variant(BubbleVariant::Destructive)
                .reaction_content(
                    Popover::new("Show error details", "Command failed with exit code 1")
                        .trigger_button(
                            Button::new("")
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::IconXs)
                                .accessible_name("Show error details")
                                .icon(
                                    ButtonIconPosition::Start,
                                    parse_svg(INFO).expect("a valid icon"),
                                ),
                        )
                        .child(Text::new(DETAILS).class("text-sm text-muted-foreground")),
                    ReactionSide::Bottom,
                    MessageAlign::End,
                ),
        )
}
