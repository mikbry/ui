//! Aspect Ratio examples from the pinned Base UI reference (MIT).
use mikui_core::components::{AspectRatio, Image, ImageFit, Text, View};

use super::{viewer_rows::Rows, viewer_rtl::localized};

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-aspect-ratio-rows.json"))
        .sample("demo", demo())
        .sample("square", square())
        .sample("portrait", portrait())
        .sample("rtl", rtl())
        .finish()
}

pub(super) fn dark_theme() -> bool {
    #[cfg(target_arch = "wasm32")]
    let dark = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .is_some_and(|s| {
            s.trim_start_matches('?')
                .split('&')
                .any(|p| p == "theme=dark")
        });
    #[cfg(not(target_arch = "wasm32"))]
    let dark = false;
    dark
}

fn photo() -> Image {
    Image::from_monochrome(
        include_bytes!("../assets/shadcn1.png"),
        if dark_theme() { 0.2 } else { 1.0 },
    )
    .expect("pinned PNG")
    .alt("Photo")
    .fit(ImageFit::Cover)
}

fn demo() -> View {
    View::new()
        .class("w-full max-w-96")
        .child(AspectRatio::new().ratio(16, 9).image(photo()))
}

fn square() -> View {
    View::new()
        .class("w-full max-w-48")
        .child(AspectRatio::new().ratio(1, 1).image(photo()))
}

fn portrait() -> View {
    View::new()
        .class("w-full max-w-40")
        .child(AspectRatio::new().ratio(9, 16).image(photo()))
}

fn rtl() -> View {
    localized(|language| {
        let caption = match language {
            "ar" => "منظر طبيعي جميل",
            "he" => "נוף יפה",
            _ => "Beautiful landscape",
        };
        View::new()
            .class("w-full max-w-96 flex flex-col gap-2")
            .child(AspectRatio::new().ratio(16, 9).image(photo()))
            .child(Text::new(caption).class("w-full text-center text-sm text-muted-foreground"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn each_frame_reserves_its_ratio_and_fills_it_with_the_photo() {
        let app = Mikui::new().child(examples());
        let tree = app.tree();
        let frames: Vec<_> = tree
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::View(v) => v.aspect_ratio.map(|ratio| (node, ratio)),
                _ => None,
            })
            .collect();
        assert_eq!(frames.len(), 4);
        for width in [320.0, 700.0] {
            let layout = mikui_layout::compute_layout(
                tree,
                mikui_layout::Size::new(width, 1200.0),
                &mikui_graphics::walker::WgpuLeafMeasure {
                    theme: &mikui_graphics::WgpuTheme::light(),
                    text_system: &mikui_text::CompositeTextSystem::new(),
                    slug_font_id: None,
                    slug_font_id_bold: None,
                    slug_font_id_medium: None,
                    viewport_width: width,
                },
            );
            for ((node, ratio), max) in frames.iter().zip([384.0_f32, 192.0, 160.0, 384.0]) {
                let frame = layout.get(node.id).unwrap();
                assert_eq!(frame.size.width, max.min(width - 16.0));
                assert_eq!(frame.size.height, ratio.height_for_width(frame.size.width));
                let image = tree.get(node.children[0]).unwrap();
                assert!(
                    matches!(&image.kind, NodeKind::Image(props) if props.fit == ImageFit::Cover)
                );
                assert_eq!(frame, layout.get(image.id).unwrap());
            }
        }
    }
}
