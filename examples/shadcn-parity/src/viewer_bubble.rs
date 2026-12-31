//! Bubble examples from the pinned Base UI reference (MIT, viewer-reference/LICENSE.md).

use mikui::{
    Bubble, BubbleGroup, BubbleVariant, Button, ButtonSize, ButtonVariant, MessageAlign,
    ReactionSide, View,
};

use super::{viewer_rows::Rows, viewer_toast::notify};

mod alignment;
mod collapsible;
mod demo;
mod group;
mod popover;
mod tooltip;
mod variants;

use alignment::alignment;
use collapsible::collapsible;
use demo::demo;
use group::group;
use popover::popover;
use tooltip::tooltip;
use variants::variants;

fn link_button() -> View {
    View::new()
        .class("flex w-full max-w-96 flex-col py-12 gap-8")
        .child(
            Bubble::new("How can I help you today?")
                .rhea()
                .variant(BubbleVariant::Muted),
        )
        .child(
            BubbleGroup::new()
                .child(
                    Bubble::new("")
                        .rhea()
                        .variant(BubbleVariant::Tinted)
                        .align(MessageAlign::End)
                        .content_button(
                            Button::new("I forgot my password")
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Default)
                                .on_press(|| notify("You clicked forgot password", false)),
                        ),
                )
                .child(
                    Bubble::new("")
                        .rhea()
                        .variant(BubbleVariant::Tinted)
                        .align(MessageAlign::End)
                        .content_button(
                            Button::new("I need help with my subscription")
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Default)
                                .on_press(|| notify("You clicked help with subscription", false)),
                        ),
                )
                .child(
                    Bubble::new("")
                        .rhea()
                        .variant(BubbleVariant::Tinted)
                        .align(MessageAlign::End)
                        .content_button(
                            Button::new("Something else. Talk to a human.")
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Default)
                                .on_press(|| {
                                    notify("You clicked something else. Talk to a human.", false)
                                }),
                        ),
                ),
        )
}

fn reactions() -> View {
    View::new()
        .class("flex w-full max-w-96 flex-col py-12 gap-12")
        .child(
            Bubble::new("I don't need tests, I know my code works.")
                .rhea()
                .variant(BubbleVariant::Muted)
                .align(MessageAlign::End)
                .reactions_at("👍 😮", ReactionSide::Bottom, MessageAlign::Start),
        )
        .child(
            Bubble::new("Bold. Fine I'll add some tests. I'll let you know when they're done.")
                .rhea()
                .variant(BubbleVariant::Muted)
                .reactions("👀 🚀 +2"),
        )
        .child(
            Bubble::new("Tests passed on the first try. All 142 of them. Looking good!")
                .rhea()
                .variant(BubbleVariant::Default)
                .align(MessageAlign::End)
                .reactions_at("🎉 👏", ReactionSide::Top, MessageAlign::Start),
        )
        .child(
            Bubble::new("Are you sure I can run this command?")
                .rhea()
                .variant(BubbleVariant::Destructive)
                .reaction_content(
                    Button::new("Yes, run it")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .on_press(|| notify("You clicked yes, running command...", true)),
                    ReactionSide::Bottom,
                    MessageAlign::End,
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
    // One chain: setting another one would replace the script faces.
    super::viewer_rtl::configure_bidi_labels(text_system, primary_faces, &[emoji])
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
