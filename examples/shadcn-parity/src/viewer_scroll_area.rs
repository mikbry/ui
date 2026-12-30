//! The three Scroll Area examples, composed from the public `ScrollArea`,
//! `Separator`, `Image` and `Text` elements.
use super::{viewer_rows::Rows, viewer_rtl::localized};
use mikui_core::components::{Image, ScrollArea, Separator, Text, View};

const ARTWORKS: [(&str, &[u8]); 3] = [
    (
        "Ornella Binni",
        include_bytes!("../images/scroll-area/ornella-binni.webp"),
    ),
    (
        "Tom Byrom",
        include_bytes!("../images/scroll-area/tom-byrom.webp"),
    ),
    (
        "Vladimir Malyavko",
        include_bytes!("../images/scroll-area/vladimir-malyavko.webp"),
    ),
];

fn tag_list(heading: &str) -> ScrollArea {
    let list = (1..=50).rev().fold(
        View::new()
            .class("flex flex-col p-4")
            .child(Text::new(heading).class("mb-4 text-sm leading-none font-medium")),
        |list, index| {
            list.child(Text::new(format!("v1.2.0-beta.{index}")).class("text-sm"))
                .child(Separator::new().class("my-2"))
        },
    );
    ScrollArea::new()
        .class("h-72 w-48 shrink-0 rounded-md border")
        .child(list)
}

fn demo() -> ScrollArea {
    tag_list("Tags")
}

fn figure(artist: &str, bytes: &[u8]) -> View {
    View::new()
        .class("flex flex-col shrink-0")
        .child(
            Image::from_encoded(bytes)
                .expect("valid bundled WebP photograph")
                .alt(format!("Photo by {artist}"))
                .class("rounded-md"),
        )
        // Two texts: a `Text` has one style. The gap stands for the word space.
        .child(
            View::new()
                .class("flex gap-0.5 pt-2")
                .child(Text::new("Photo by").class("text-xs text-muted-foreground"))
                .child(Text::new(artist).class("text-xs font-semibold")),
        )
}

fn horizontal_demo() -> ScrollArea {
    let gallery = ARTWORKS.into_iter().fold(
        View::new().class("flex w-max gap-4 p-4"),
        |gallery, (artist, bytes)| gallery.child(figure(artist, bytes)),
    );
    ScrollArea::new()
        .class("w-full max-w-96 shrink-0 rounded-md border whitespace-nowrap")
        .horizontal_scrollbar()
        .child(gallery)
}

fn rtl() -> View {
    localized(|language| {
        tag_list(match language {
            "en" => "Tags",
            "he" => "תגיות",
            _ => "العلامات",
        })
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-scroll-area-rows.json"))
        .sample("demo", demo())
        .sample("horizontal-demo", horizontal_demo())
        .sample("rtl", rtl())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn fifty_tags_in_two_lists_and_three_photographs() {
        let app = Mikui::new().child(examples());
        let tree = app.tree();
        let text = |wanted: &str| {
            tree.nodes()
                .filter(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == wanted))
                .count()
        };
        assert_eq!(text("v1.2.0-beta.50"), 2);
        assert_eq!(text("v1.2.0-beta.1"), 2);
        assert_eq!(
            tree.nodes()
                .filter(|node| matches!(node.kind, NodeKind::Image(_)))
                .count(),
            3
        );
    }
}
