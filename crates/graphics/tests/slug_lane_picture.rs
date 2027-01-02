//! What the `slug` feature does to a picture: with it, text is drawn from the
//! outlines of a selected font; without it, every text stays on the bitmap lane.
//!
//! The gate names `gpu-tests` only, so the build without `slug` runs too.
#![cfg(feature = "gpu-tests")]

use std::sync::Arc;

use mikui_graphics::{
    capture_scene_rgba, Color, FontFaceId, FontWeight, OffscreenRenderer, Point, Rect, Scene, Size,
    Text, TextAlign, TextStyle,
};
use mikui_text::{CompositeTextSystem, FontId};

const WIDTH: usize = 320;
const HEIGHT: usize = 80;
/// Where the text is laid out.
const AREA: [usize; 4] = [24, 20, 264, 40];
/// How far ink may reach past the text's area.
const MARGIN: usize = 4;

fn scene(text: Option<&str>) -> Scene {
    let mut scene = Scene::new(Size::new(WIDTH as f32, HEIGHT as f32));
    if let Some(content) = text {
        let [x, y, width, height] = AREA.map(|v| v as f32);
        scene.text(Text {
            rect: Rect::new(Point::new(x, y), Size::new(width, height)),
            content: content.into(),
            style: TextStyle {
                font: FontFaceId(0),
                font_size_px: 28.0,
                line_height_px: 36.0,
                color: Color::rgb(1.0, 0.0, 0.0),
                align: TextAlign::Start,
                weight: FontWeight::Regular,
                base_direction: Default::default(),
            },
        });
    }
    scene
}

fn inside(index: usize, margin: usize) -> bool {
    let (x, y) = (index % WIDTH, index / WIDTH);
    let [left, top, width, height] = AREA;
    (left - margin..left + width + margin).contains(&x)
        && (top - margin..top + height + margin).contains(&y)
}

/// Pixels of the text's area that are clearly red on the plain background.
fn ink(picture: &[u8]) -> usize {
    picture
        .chunks_exact(4)
        .enumerate()
        .filter(|(i, p)| inside(*i, 0) && p[0] > 128 && p[1] < 128 && p[2] < 128)
        .count()
}

#[test]
fn only_the_slug_feature_changes_how_a_selected_font_is_drawn() {
    let backend = if cfg!(target_os = "macos") {
        wgpu::Backend::Metal
    } else {
        wgpu::Backend::Vulkan
    };
    let gpu = OffscreenRenderer::with_backends(backend.into(), WIDTH as u32, HEIGHT as u32)
        .expect("a GPU adapter");
    assert_eq!(gpu.adapter_info().backend, backend);

    let mut fonts = CompositeTextSystem::new();
    let data = include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf");
    let font = fonts
        .register_sfnt_face(Arc::from(data.as_slice()), 0)
        .expect("the Lato fixture");

    let capture = |text: Option<&str>, font: Option<FontId>| {
        capture_scene_rgba(&gpu, &scene(text), &fonts, font).expect("a picture")
    };
    let blank = capture(None, None);
    let with_font = capture(Some("Outline 123"), Some(font));
    let without_font = capture(Some("Outline 123"), None);

    for (name, picture) in [("with a font", &with_font), ("without", &without_font)] {
        let count = ink(picture);
        eprintln!("ink {name}: {count} pixels");
        assert!(count > 100, "no text {name}: {count} red pixels");
        let stray = picture
            .chunks_exact(4)
            .zip(blank.chunks_exact(4))
            .enumerate()
            .filter(|(i, (a, b))| !inside(*i, MARGIN) && a != b)
            .count();
        assert_eq!(stray, 0, "changed pixels away from the text, {name}");
    }

    let differing = with_font
        .chunks_exact(4)
        .zip(without_font.chunks_exact(4))
        .enumerate()
        .filter(|(i, (a, b))| inside(*i, MARGIN) && a != b)
        .count();
    eprintln!("differing: {differing} pixels");
    if cfg!(feature = "slug") {
        assert!(
            differing > 100,
            "the font's outlines were not drawn: {differing} pixels differ"
        );
    } else {
        assert!(with_font == without_font, "the font changed the picture");
    }
}
