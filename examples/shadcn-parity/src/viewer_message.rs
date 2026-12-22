//! Shared compositions for the pinned Base UI Message examples.

use mikui_core::components::{
    Attachment, Avatar, AvatarSize, Bubble, BubbleGroup, BubbleVariant, Button, ButtonIconPosition,
    ButtonSize, Icon, IconLabel, Image, Marker, Message, MessageAlign, MessageFooter, MessageGroup,
    MessageThread, View,
};
use mikui_core::headless::ButtonVariant;

use super::{
    viewer_empty_icons::REFRESH, viewer_icons::document, viewer_marker_icons::FILE_TEXT,
    viewer_rows::Rows,
};

const RABBIT: &[u8] = include_bytes!("../viewer-reference/assets/avatars/02.png");
const AVATAR: &[u8] = include_bytes!("../viewer-reference/assets/avatars/03.png");
const ME: &[u8] = include_bytes!("../viewer-reference/assets/avatars/10.png");
const WORKSPACE: &[u8] = include_bytes!("../images/attachment/workspace.webp");

// Lucide glyphs from the pinned viewer reference (ISC).
const COPY: &str = r#"<path d="M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H10a2 2 0 0 1-2-2V10a2 2 0 0 1 2-2Z"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>"#;
const THUMBS_UP: &str = r#"<path d="M7 10v12"/><path d="M15 5.88 14 10h5.83a2 2 0 0 1 1.92 2.56l-2.33 8A2 2 0 0 1 17.5 22H4a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h2.76a2 2 0 0 0 1.79-1.11L12 2a3.13 3.13 0 0 1 3 3.88Z"/>"#;
const THUMBS_DOWN: &str = r#"<path d="M17 14V2"/><path d="M9 18.12 10 14H4.17a2 2 0 0 1-1.92-2.56l2.33-8A2 2 0 0 1 6.5 2H20a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-2.76a2 2 0 0 0-1.79 1.11L12 22a3.13 3.13 0 0 1-3-3.88Z"/>"#;
const DOWNLOAD: &str = r#"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/>"#;

fn portrait(bytes: &[u8], alt: &str, fallback: &str) -> Avatar {
    let image = Image::from_encoded(bytes)
        .expect("valid pinned portrait")
        .alt(alt);
    Avatar::new(fallback).image(image).size(AvatarSize::Default)
}

fn incoming(text: &str) -> Bubble {
    Bubble::message(text).variant(BubbleVariant::Muted)
}

fn outgoing(text: &str) -> Bubble {
    Bubble::message(text)
}

fn action(label: &'static str, paths: &str, size: ButtonSize, variant: ButtonVariant) -> Button {
    Button::new("")
        .accessible_name(label)
        .title(label)
        // The reference buttons accept focus and activation without an app action.
        .on_press(move || {
            // Let the browser checks observe the real activation on either renderer.
            #[cfg(target_arch = "wasm32")]
            if let (Some(window), Ok(event)) = (
                web_sys::window(),
                web_sys::Event::new(&format!("viewer:press:{label}")),
            ) {
                let _ = window.dispatch_event(&event);
            }
        })
        .size(size)
        .variant(variant)
        .icon(ButtonIconPosition::Start, document(paths))
}

fn demo() -> MessageThread {
    MessageThread::new()
        .child(
            Message::new()
                .inline()
                .align(MessageAlign::End)
                .avatar_image(portrait(ME, "@me", "ME"))
                .child(outgoing("Deploying to prod real quick.")),
        )
        .child(
            Message::new()
                .inline()
                .avatar_image(portrait(RABBIT, "@rabbit", "R"))
                .child(incoming("It's 4:55 PM. On a Friday.")),
        )
        .child(
            Message::new()
                .inline()
                .align(MessageAlign::End)
                .avatar_image(portrait(ME, "@me", "ME"))
                .child(outgoing("It's a one-line change."))
                .footer("Delivered"),
        )
        .child(
            Message::new()
                .inline()
                .avatar_image(portrait(RABBIT, "@rabbit", "R"))
                .child(
                    BubbleGroup::new()
                        .child(incoming("It's always a one-line change 😭."))
                        .child(
                            incoming("Alright, let me take a look.")
                                .named_reactions("👍", "Reactions: thumbs up"),
                        ),
                ),
        )
        .child(Marker::new("Oliver is typing...").status().shimmer())
}

fn avatar() -> MessageThread {
    MessageThread::new()
        .child(
            Message::new()
                .inline()
                .avatar_image(portrait(AVATAR, "@avatar", "R"))
                .child(incoming("The build failed during dependency installation.")),
        )
        .child(
            Message::new()
                .inline()
                .align(MessageAlign::End)
                .avatar_image(portrait(ME, "@avatar", "R"))
                .child(outgoing("Can you share the exact error?")),
        )
        .child(
            Message::new()
                .inline()
                .avatar_image(portrait(AVATAR, "@avatar", "R"))
                .child(
                    BubbleGroup::new()
                        .child(incoming("Here's the error from the logs"))
                        .child(incoming("Something went wrong with the build. The libraries are not installed correctly. Try running the build again.")),
                ),
        )
}

fn group() -> MessageThread {
    MessageThread::new().child(
        MessageGroup::new()
            .inline()
            .child(
                Message::new()
                    .inline()
                    .avatar_slot()
                    .child(incoming("I checked the registry addresses.")),
            )
            .child(
                Message::new()
                    .inline()
                    .avatar_image(portrait(RABBIT, "@avatar", "CN"))
                    .child(incoming(
                        "The component and example JSON now live under the UI registry.",
                    )),
            ),
    )
}

fn header_footer() -> MessageThread {
    MessageThread::new()
        .spacious()
        .child(
            Message::new()
                .inline()
                .header("Olivia")
                .child(incoming("I already checked the logs.")),
        )
        .child(
            Message::new()
                .inline()
                .align(MessageAlign::End)
                .child(outgoing(
                    "Send the report to the team. Ping @shadcn if you need help.",
                ))
                .footer_content(MessageFooter::new().status("Read").detail("Yesterday")),
        )
}

fn actions() -> MessageThread {
    MessageThread::new()
        .spacious()
        .child(
            Message::new()
                .inline()
                .child(incoming(
                    "The install failure is coming from the workspace package.",
                ))
                .footer_content(
                    MessageFooter::new()
                        .action(action("Copy", COPY, ButtonSize::Icon, ButtonVariant::Ghost))
                        .action(action(
                            "Like",
                            THUMBS_UP,
                            ButtonSize::Icon,
                            ButtonVariant::Ghost,
                        ))
                        .action(action(
                            "Dislike",
                            THUMBS_DOWN,
                            ButtonSize::Icon,
                            ButtonVariant::Ghost,
                        )),
                ),
        )
        .child(
            Message::new()
                .inline()
                .align(MessageAlign::End)
                .child(outgoing("Okay drop me a link. Taking a look..."))
                .footer_content(
                    MessageFooter::new()
                        .failure("Failed to send")
                        .action(action(
                            "Retry",
                            REFRESH,
                            ButtonSize::IconXs,
                            ButtonVariant::Ghost,
                        )),
                ),
        )
}

fn attachment() -> MessageThread {
    let workspace = Image::from_encoded(WORKSPACE)
        .expect("valid bundled Workspace photo")
        .alt("Workspace");
    MessageThread::new()
        .spacious()
        .child(
            Message::new()
                .inline()
                .align(MessageAlign::End)
                .child(Attachment::preview(workspace))
                .child(outgoing(
                    "Here's the image. Can you add it to the PDF? Use it for the cover page.",
                )),
        )
        .child(
            Message::new()
                .inline()
                .child(incoming(
                    "Done. Here's the PDF with the image added as the cover page.",
                ))
                .child(
                    Attachment::file("sales-dashboard.pdf")
                        .description("PDF · 2.4 MB")
                        .icon(Icon::from_document(
                            document(FILE_TEXT),
                            IconLabel::Decorative,
                        ))
                        .action(action(
                            "Download",
                            DOWNLOAD,
                            ButtonSize::IconSm,
                            ButtonVariant::Secondary,
                        )),
                ),
        )
        .child(
            Message::new()
                .inline()
                .align(MessageAlign::End)
                .child(outgoing("Thanks. Looks good.")),
        )
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-message-rows.json"))
        .sample("demo", demo())
        .sample("avatar", avatar())
        .sample("group", group())
        .sample("header-footer", header_footer())
        .sample("actions", actions())
        .sample("attachment", attachment())
        .finish()
}

#[test]
fn shared_message_examples_mount_all_rows_and_pinned_portraits() {
    use mikui_core::components::Mikui;
    use mikui_runtime::{view_geometry::ElementAttributes, NodeKind};

    let app = Mikui::new().child(examples());
    let tree = app.tree();
    assert_eq!(
        tree.nodes()
            .filter(|node| tree
                .presentation::<ElementAttributes>(node.id)
                .is_some_and(|attrs| attrs
                    .0
                    .iter()
                    .any(|(name, value)| *name == "data-slot" && value == "message")))
            .count(),
        16,
    );
    let named = tree
        .nodes()
        .map(|node| mikui_runtime::tree_access_semantics(tree, node))
        .find(|semantics| semantics.name.as_deref() == Some("Reactions: thumbs up"))
        .unwrap();
    assert_eq!(named.role, mikui_runtime::AccessRole::Group);
    assert!(!named.focusable);
    assert_eq!(
        tree.nodes()
            .filter(
                |node| matches!(&node.kind, NodeKind::Button(button) if button.on_press.is_some())
            )
            .count(),
        5
    );
    for (alt, count) in [("@me", 2), ("@rabbit", 2), ("@avatar", 4), ("Workspace", 1)] {
        assert_eq!(
            tree.nodes()
                .filter(|node| matches!(
                    &node.kind, NodeKind::Image(image) if image.alt.as_deref() == Some(alt)
                ))
                .count(),
            count,
            "{alt}",
        );
    }
}
