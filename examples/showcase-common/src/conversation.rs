//! One static thread for the grouped showcases and component selector.

use mikui_core::components::{
    Attachment, AttachmentGroup, AttachmentOrientation, AttachmentSize, AttachmentState, Bubble,
    BubbleGroup, BubbleVariant, Button, Icon, IconLabel, IconStatus, Image, Marker, MarkerVariant,
    Message, MessageAlign, MessageGroup, ReactionSide, View,
};
use mikui_core::headless::ButtonVariant;

/// A file outline, stroked with the text colour.
const FILE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M6 3h8l4 4v14H6z"/></svg>"#;
/// An exclamation mark, stroked with the text colour.
const ALERT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M12 4v11M12 19v1"/></svg>"#;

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
                                    .icon(Icon::from_document(
                                        mikui_svg::icon_document(FILE_SVG).unwrap(),
                                        IconLabel::Named("PDF".into()),
                                    ))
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
                    .icon(Icon::status(IconStatus::Ok, IconLabel::Decorative))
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
                                    .icon(Icon::from_document(
                                        mikui_svg::icon_document(ALERT_SVG).unwrap(),
                                        IconLabel::Named("Error".into()),
                                    ))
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
