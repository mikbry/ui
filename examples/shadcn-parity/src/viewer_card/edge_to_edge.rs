use mikui::{
    Button, ButtonSize, ButtonVariant, Card, CardContent, CardFooter, CardHeader, ScrollArea, Text,
};

pub fn edge_to_edge() -> Card {
    let scroll = [
        "These terms govern your use of the workspace, including access to shared documents, project files, and collaboration tools.",
        "You are responsible for the content you upload and for ensuring that your team has the appropriate permissions to view or edit it.",
        "We may update features or limits as the service evolves. When those changes materially affect your workflow, we will notify your workspace administrators.",
        "By continuing, you agree to keep your account credentials secure and to follow your organization's acceptable use policies.",
    ]
    .into_iter()
    .fold(
        ScrollArea::new().class("w-full h-48 flex flex-col gap-4 px-4 py-4 border-t"),
        |body, paragraph| body.child(Text::new(paragraph).class("text-sm leading-relaxed")),
    );

    Card::new()
        .class("w-full max-w-96")
        .heading(CardHeader::new(
            "Terms of Service",
            "Review the terms before accepting the agreement.",
        ))
        .content(
            CardContent::new()
                .edge_to_edge(true)
                .class("bg-muted/50")
                .child(scroll),
        )
        .footer(
            CardFooter::new()
                .class("justify-end gap-2")
                .child(
                    Button::new("Decline")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Default)
                        .on_press(|| {}),
                )
                .child(
                    Button::new("Accept")
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Default)
                        .on_press(|| {}),
                ),
        )
}
