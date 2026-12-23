//! Bubble examples from the pinned Base UI reference (MIT, viewer-reference/LICENSE.md).

use mikui_core::components::{
    Bubble, BubbleGroup, Button, ButtonIconPosition, ButtonSize, Collapsible, Popover, Text,
    Tooltip, View,
};
use mikui_core::headless::ButtonVariant;
use mikui_runtime::conversation::{BubbleVariant, MessageAlign, ReactionSide};

use super::{viewer_icons::document, viewer_rows::Rows, viewer_toast::notify};
use BubbleVariant::{Default, Destructive, Ghost, Muted, Outline, Secondary, Tinted};
use MessageAlign::{End, Start};
use ReactionSide::{Bottom, Top};

fn thread(class: &str) -> View {
    View::new().class(format!("flex w-full max-w-96 flex-col py-12 {class}"))
}

fn bubble(text: &str, variant: BubbleVariant) -> Bubble {
    Bubble::new(text).rhea().variant(variant)
}

fn demo() -> View {
    thread("gap-8")
        .child(bubble("Hey there! what's up?", Default).align(End))
        .child(
            BubbleGroup::new()
                .child(bubble("Hey! Want to see chat bubbles?", Muted))
                .child(bubble("I can group messages, switch sides, and keep the whole thread easy to scan.", Muted).reactions("👍")),
        )
        .child(bubble("Sure. Hit me with your best demo.", Default).align(End))
        .child(bubble("Yes. You are reading a demo that is demoing itself. Very meta. Very on-brand.", Muted).reactions("👍 🔥 👀 +2"))
}

fn variants() -> View {
    thread("gap-12")
        .child(bubble("This is the default primary bubble.", Default))
        .child(bubble("This is the secondary variant.", Secondary).align(End))
        .child(bubble("This one is muted. It uses a lower emphasis color for the chat bubble.", Muted).reactions("👍"))
        .child(bubble("This one is tinted. The tint is a softer color derived from the primary color.", Tinted).align(End))
        .child(bubble("We can also use an outlined variant.", Outline))
        .child(bubble("Or a destructive variant with a reaction.", Destructive).align(End).reactions("🔥"))
        .child(bubble("", Ghost).content(Text::from_markup(concat!(
            "Ghost bubbles work for assistant text, <strong>markdown</strong>, and other content that should not be framed.<br><br>",
            "This is perfect for assistant messages that should not have a frame and can take the full width of the container. You can also render <code>code</code> in it.<br><br>",
            "Ghost bubbles are full width and can take the full width of the container."
        )).class("text-sm leading-relaxed")))
}

fn alignment() -> View {
    thread("gap-8")
        .child(bubble(
            "This bubble is aligned to the start. This is the default alignment.",
            Muted,
        ))
        .child(
            bubble(
                "This bubble is aligned to the end. Use this for user messages.",
                Default,
            )
            .align(End),
        )
}

fn group() -> View {
    thread("gap-8")
        .child(bubble("Can you tell me what's the issue?", Muted))
        .child(
            BubbleGroup::new()
                .child(bubble("You tell me!", Default).align(End))
                .child(bubble("It worked yesterday. You broke it!", Default).align(End))
                .child(
                    bubble("Find the bug and fix it.", Default)
                        .align(End)
                        .reactions_at("👀", Bottom, Start),
                ),
        )
        .child(bubble(
            "Want me to diff yesterday's you against today's you? It's a bit embarrassing.",
            Muted,
        ))
}

fn reply(label: &str, message: &'static str) -> Bubble {
    bubble("", Tinted).align(End).content_button(
        Button::new(label)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Default)
            .on_press(move || notify(message, false)),
    )
}

fn link_button() -> View {
    thread("gap-8")
        .child(bubble("How can I help you today?", Muted))
        .child(
            BubbleGroup::new()
                .child(reply("I forgot my password", "You clicked forgot password"))
                .child(reply(
                    "I need help with my subscription",
                    "You clicked help with subscription",
                ))
                .child(reply(
                    "Something else. Talk to a human.",
                    "You clicked something else. Talk to a human.",
                )),
        )
}

fn reactions() -> View {
    thread("gap-12")
        .child(
            bubble("I don't need tests, I know my code works.", Muted)
                .align(End)
                .reactions_at("👍 😮", Bottom, Start),
        )
        .child(
            bubble(
                "Bold. Fine I'll add some tests. I'll let you know when they're done.",
                Muted,
            )
            .reactions("👀 🚀 +2"),
        )
        .child(
            bubble(
                "Tests passed on the first try. All 142 of them. Looking good!",
                Default,
            )
            .align(End)
            .reactions_at("🎉 👏", Top, Start),
        )
        .child(
            bubble("Are you sure I can run this command?", Destructive).reaction_content(
                Button::new("Yes, run it")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .on_press(|| notify("You clicked yes, running command...", true)),
                Bottom,
                End,
            ),
        )
}

fn collapsible() -> View {
    const REVIEW: &str = "The accessibility review found two focus states that were visually too subtle in dark mode.

I checked the dialog, menu, and drawer paths because each one renders focusable controls inside a layered surface.

The dialog and drawer are fine. The menu needs the hover and focus tokens split so keyboard focus stays visible when the pointer is not involved.

I also recommend keeping the change in the style file instead of the primitive so the other themes can choose their own focus treatment later.";
    thread("gap-8")
        .child(bubble("How can I help you today?", Muted))
        .child(
            bubble("", Muted).align(End).content(
                Collapsible::new("Show more")
                    .class("flex flex-col items-start")
                    .text_preview(REVIEW, 180, "Show less"),
            ),
        )
}

fn reaction_icon(label: &str, icon: &str) -> Button {
    Button::new("")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::IconXs)
        .accessible_name(label)
        .icon(ButtonIconPosition::Start, document(icon))
}

fn tooltip() -> View {
    const CHECK: &str = r#"<path d="m20 6-11 11-5-5"/>"#;
    thread("gap-4")
        .child(bubble("Did you remove the stale route?", Secondary))
        .child(
            bubble("Yes, removed it from the registry.", Default)
                .align(End)
                .reaction_content(
                    Tooltip::new("Read on Jan 5, 2026 at 4:32 PM")
                        .trigger(reaction_icon("Read receipt", CHECK)),
                    Bottom,
                    End,
                ),
        )
}

fn popover() -> View {
    const INFO: &str = r#"<circle cx="12" cy="12" r="10"/><path d="M12 16v-4m0-4h.01"/>"#;
    thread("gap-4")
        .child(bubble("Run the build script.", Default).align(End))
        .child(
            bubble("Failed to run the command.", Destructive).reaction_content(
                Popover::new("Show error details", "Command failed with exit code 1")
                    .trigger_button(reaction_icon("Show error details", INFO))
                    .child(
                        Text::new("ENOENT: no such file or directory, open pnpm-lock.yaml")
                            .class("text-sm text-muted-foreground"),
                    ),
                Bottom,
                End,
            ),
        )
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-bubble-rows.json"))
        .sample("demo", demo())
        .sample("variants", variants())
        .sample("alignment", alignment())
        .sample("group", group())
        .sample("link-button", link_button())
        .sample("reactions", reactions())
        .sample("collapsible", collapsible())
        .sample("tooltip", tooltip())
        .sample("popover", popover())
        .finish()
}

#[cfg(feature = "webgpu-canvas")]
pub(super) fn configure_emoji_labels(
    text_system: &mut mikui_text::CompositeTextSystem,
    primary_faces: &[mikui_text::FontId],
) -> Result<(), &'static str> {
    let emoji = text_system
        .register_sfnt_face(
            std::sync::Arc::from(&include_bytes!("../fonts/emoji/NotoEmoji-Regular.ttf")[..]),
            0,
        )
        .map_err(|_| "Cannot load Noto Emoji")?;
    for &face in primary_faces {
        text_system
            .set_fallback_chain(face, &[emoji])
            .map_err(|_| "Cannot configure emoji fallback")?;
    }
    text_system.enable_bidi_labels();
    Ok(())
}

#[cfg(test)]
mod tests {
    use mikui_core::components::{disclosure, Mikui};
    use mikui_runtime::NodeKind;

    #[test]
    fn bubble_preview_uses_the_retained_disclosure() {
        let mut app = Mikui::new().child(super::collapsible());
        let trigger = app.tree().nodes().find(|node| matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "disclosure_trigger")).unwrap().id;
        let label = |app: &Mikui| {
            let NodeKind::Custom { props, .. } = &app.tree().get(trigger).unwrap().kind else {
                unreachable!()
            };
            disclosure::active_label(props).to_owned()
        };
        assert_eq!(label(&app), "Show more");
        disclosure::toggle_disclosure(app.tree_mut(), trigger).unwrap();
        assert_eq!(label(&app), "Show less");
        assert!(app.tree().nodes().any(|node| matches!(&node.kind, NodeKind::Text(text) if text.content.contains("choose their own focus treatment later"))));
        disclosure::toggle_disclosure(app.tree_mut(), trigger).unwrap();
        assert_eq!(label(&app), "Show more");
        assert!(!app.tree().nodes().any(|node| matches!(&node.kind, NodeKind::Text(text) if text.content.contains("choose their own focus treatment later"))));
    }

    #[cfg(feature = "webgpu-canvas")]
    #[test]
    fn emoji_labels_use_the_outline_fallback() {
        use mikui_text::{
            Affine2Fixed, CompositeTextSystem, LayoutSpec, OutlineKey, TextRenderClass, TextSystem,
        };
        use std::sync::Arc;
        let mut system = CompositeTextSystem::new();
        let lato = system
            .register_sfnt_face(
                Arc::from(&include_bytes!("../fonts/lato/Lato-Regular.ttf")[..]),
                0,
            )
            .unwrap();
        super::configure_emoji_labels(&mut system, &[lato]).unwrap();
        let spec = LayoutSpec {
            font_id: lato,
            ..LayoutSpec::default()
        };
        for emoji in ["👍", "🔥", "👀", "😮", "🚀", "🎉", "👏"] {
            let run = system.layout(emoji, &spec, None).remove(0);
            assert_ne!(run.font_id, lato);
            assert_eq!(run.render_class, TextRenderClass::Slug);
            assert!(run.glyphs.iter().all(|glyph| glyph.glyph_id != 0));
        }

        let prefix = "Current build ";
        let runs = system.layout(&format!("{prefix}😭!"), &spec, Some(100.0));
        assert!(runs.iter().any(|run| run.font_id == lato));
        let cluster = prefix.chars().count() as u32;
        let (run, glyph) = runs
            .iter()
            .find_map(|run| {
                run.glyphs
                    .iter()
                    .find(|glyph| glyph.cluster == cluster)
                    .map(|glyph| (run, glyph))
            })
            .expect("mixed text retains the emoji glyph");
        assert_ne!(run.font_id, lato);
        assert_eq!(run.render_class, TextRenderClass::Slug);
        assert_ne!(glyph.glyph_id, 0);
        let outline = system
            .glyph_outline(&OutlineKey {
                font_id: run.font_id,
                font_generation: run.font_generation,
                glyph_id: glyph.glyph_id,
                variations: run.variations.clone(),
                synthesis_flags: run.synthesis_flags,
                transform: Affine2Fixed::IDENTITY,
            })
            .unwrap();
        assert!(!outline.commands.is_empty());
    }
}
