//! One static thread for the grouped showcases and component selector.

use mikui_core::components::{
    Attachment, AttachmentGroup, AttachmentOrientation, AttachmentSize, AttachmentState, Bubble,
    BubbleGroup, BubbleVariant, Button, Image, Marker, MarkerVariant, Message, MessageAlign,
    MessageGroup, ReactionSide, View,
};
use mikui_core::headless::ButtonVariant;

fn selected(label: &str) {
    #[cfg(feature = "web")]
    web_sys::console::log_1(&label.into());
    #[cfg(not(feature = "web"))]
    eprintln!("{label}");
}

pub fn conversation() -> View {
    View::new().child(
        MessageGroup::new()
            .child(Marker::new("Today").variant(MarkerVariant::Separator))
            .child(
                Message::new()
                    .avatar("AL")
                    .header("Alex Lee")
                    .child(
                        BubbleGroup::new()
                            .child(
                                Bubble::new("Can you review the route?")
                                    .variant(BubbleVariant::Secondary),
                            )
                            .child(
                                Bubble::new("I marked the stops near the river.")
                                    .variant(BubbleVariant::Muted)
                                    .reactions("+1"),
                            ),
                    )
                    .child(
                        AttachmentGroup::new()
                            .child(
                                Attachment::new("Route.pdf")
                                    .icon("PDF")
                                    .description("2 pages")
                                    .on_open(|| selected("Opened Route.pdf"))
                                    .action(
                                        Button::new("Save")
                                            .variant(ButtonVariant::Ghost)
                                            .on_press(|| selected("Saved Route.pdf")),
                                    ),
                            )
                            .child(
                                Attachment::new("Swatches.png")
                                    .image(Image::from_encoded(super::CHECKERBOARD_PNG).unwrap())
                                    .orientation(AttachmentOrientation::Vertical)
                                    .size(AttachmentSize::Sm)
                                    .state(AttachmentState::Processing)
                                    .description("Processing"),
                            ),
                    )
                    .footer("09:41"),
            )
            .child(
                Message::new()
                    .align(MessageAlign::End)
                    .avatar("ME")
                    .header("You")
                    .child(Bubble::new("Yes, I can take a look."))
                    .child(
                        Bubble::new("Is the last stop by the bridge?")
                            .variant(BubbleVariant::Tinted),
                    )
                    .footer("09:42 · Read"),
            )
            .child(
                Marker::new("New messages")
                    .icon("•")
                    .variant(MarkerVariant::Border),
            )
            .child(
                Message::new()
                    .header("Alex Lee")
                    .child(
                        Bubble::new("Yes. Here is the full stop name.")
                            .variant(BubbleVariant::Ghost),
                    )
                    .child(
                        Bubble::new("Rivière–東京–PontdesArts–PromenadedesQuais–PasserelleduParc")
                            .variant(BubbleVariant::Outline)
                            .reactions_at("2 votes", ReactionSide::Top, MessageAlign::Start),
                    )
                    .child(
                        AttachmentGroup::new()
                            .child(
                                Attachment::new("Stops.csv")
                                    .description("Waiting")
                                    .state(AttachmentState::Idle),
                            )
                            .child(
                                Attachment::new("Map.png")
                                    .description("Uploading")
                                    .state(AttachmentState::Uploading),
                            )
                            .child(
                                Attachment::new("Notes.txt")
                                    .icon("!")
                                    .description("Unavailable")
                                    .state(AttachmentState::Error)
                                    .size(AttachmentSize::Xs)
                                    .action(
                                        Button::new("Retry")
                                            .variant(ButtonVariant::Ghost)
                                            .disabled(true),
                                    ),
                            ),
                    )
                    .child(
                        Bubble::new("The notes could not be shared.")
                            .variant(BubbleVariant::Destructive),
                    ),
            )
            .child(Marker::new("End of conversation")),
    )
}
