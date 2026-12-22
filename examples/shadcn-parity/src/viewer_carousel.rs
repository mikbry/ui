//! Shared Base UI Carousel examples. Image-free slides use the ordinary
//! Card, AspectRatio, Button and Text builders on both platforms.
use super::{viewer_icons::document, viewer_rows::Rows, viewer_rtl::localized};
use mikui_core::components::{
    AspectRatio, Button, ButtonIconPosition, ButtonSize, Card, Carousel, Text, View,
};
use mikui_core::headless::{ButtonVariant, CarouselOrientation};
use std::time::Duration;

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-carousel-rows.json"))
        .sample("demo", demo())
        .sample("size", size())
        .sample("spacing", spacing())
        .sample("orientation", orientation())
        .sample("api", api())
        .sample("plugin", plugin())
        .sample("rtl", rtl())
        .finish()
}

fn control(label: &str, path: &str) -> Button {
    Button::new("")
        .accessible_name(label)
        .icon(ButtonIconPosition::Start, document(path))
        .size(ButtonSize::IconSm)
        .variant(ButtonVariant::Outline)
        .rounded(true)
        .on_press(|| {})
}

fn slides(language: &str, font: &str, vertical: bool) -> Carousel {
    let (previous, next) = if vertical {
        (
            r#"<path d="m18 15-6-6-6 6"/>"#,
            r#"<path d="m6 9 6 6 6-6"/>"#,
        )
    } else {
        let left = r#"<path d="m15 18-6-6 6-6"/>"#;
        let right = r#"<path d="m9 18 6-6-6-6"/>"#;
        if language == "en" {
            (left, right)
        } else {
            (right, left)
        }
    };
    let carousel = Carousel::new(
        control("Previous slide", previous),
        control("Next slide", next),
    );
    (1..=5).fold(carousel, |carousel, number| {
        let label = if language == "ar" {
            char::from_u32(0x660 + number).unwrap().to_string()
        } else {
            number.to_string()
        };
        let text = Text::new(label).class(format!("{font} font-semibold"));
        let card = if vertical {
            Card::new()
                .class("flex items-center justify-center")
                .child(text)
        } else {
            Card::new().class("flex flex-col py-4").child(
                AspectRatio::new()
                    .class("flex items-center justify-center")
                    .child(text),
            )
        };
        carousel.slide(card)
    })
}

fn demo() -> Carousel {
    slides("en", "text-4xl", false)
}

fn size() -> Carousel {
    slides("en", "text-3xl", false).visible(2, 3)
}

fn spacing() -> Carousel {
    slides("en", "text-2xl", false).visible(2, 3).gap(4)
}

fn orientation() -> Carousel {
    slides("en", "text-3xl", true)
        .orientation(CarouselOrientation::Vertical)
        .visible(2, 2)
        .gap(4)
}

fn api() -> Carousel {
    demo().compact_width(160).inset(1).counter(true)
}

fn plugin() -> Carousel {
    demo().compact_width(160).autoplay(Duration::from_secs(2))
}

fn rtl() -> View {
    localized(|language| {
        View::new()
            .class("w-full flex flex-col items-center")
            .child(slides(language, "text-4xl", false))
    })
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn debug_carousels(canvas: &mikui_web::canvas::CanvasHandle) -> String {
    use mikui_core::components::carousel::{parts, selection};
    canvas.inspect(|tree,layouts| {
        let center = |node| {
            layouts.iter().find(|l| l.node == node).map(|layout| {
            let r = layout.rect;
            serde_json::json!({"x": r.origin.x + r.size.width / 2.0, "y": r.origin.y + r.size.height / 2.0})
        })
        };
        let result = tree.nodes().filter_map(|node| {
 let root=node.id;
                let parts = parts(tree, root)?;
                let visible = tree
                    .get(parts.track)?
                    .children
                    .iter()
                    .filter(|slide| center(**slide).is_some())
                    .count();
                Some(serde_json::json!({
                    "back": center(parts.previous), "next": center(parts.next),
                    "track": center(parts.track), "visible": visible, "index": selection(tree, root)
                }))
            })
            .collect::<Vec<_>>();
        serde_json::to_string(&result).unwrap()
    })
}
