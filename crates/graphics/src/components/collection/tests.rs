use super::*;
use crate::scene::Primitive;

const LOCKED: CollectionCard<'static> = CollectionCard {
    label: "Unknown artifact",
    state: CollectionCardState::Locked {
        placeholder: "Locked",
    },
};

#[test]
fn found_and_locked_cards_share_caption_layout_but_only_found_uses_an_image() {
    let theme = WgpuTheme::dark();
    let size = Size::new(120.0, 120.0);
    let rect = Rect::new(Point::new(0.0, 0.0), size);
    let found = CollectionCard {
        label: "Artifact",
        state: CollectionCardState::Found {
            source: ImageSource::Host(42),
            natural_size: Size::new(240.0, 100.0),
            fit: ImageFit::Cover,
        },
    };
    let mut found_scene = Scene::new(size);
    let mut locked_scene = Scene::new(size);
    collection_card(&mut found_scene, rect, &found, &theme);
    collection_card(&mut locked_scene, rect, &LOCKED, &theme);

    let placed = found_scene
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            Primitive::Image(image) => Some(image),
            _ => None,
        })
        .unwrap();
    assert_eq!(placed.source, ImageSource::Host(42));
    assert!(placed.uv_min[0] > 0.0);
    let media = placed.rect;
    assert!(locked_scene
        .primitives
        .iter()
        .all(|primitive| !matches!(primitive, Primitive::Image(_))));

    let texts = |scene: Scene| {
        scene
            .primitives
            .into_iter()
            .filter_map(|primitive| match primitive {
                Primitive::Text(text) => Some(text),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let found_text = texts(found_scene);
    let locked_text = texts(locked_scene);
    assert_eq!(found_text.len(), 1);
    assert_eq!(locked_text.len(), 2);
    assert_eq!(found_text[0].content, "Artifact");
    assert_eq!(locked_text[0].content, "Locked");
    assert_eq!(locked_text[1].content, "Unknown artifact");
    assert_eq!(found_text[0].rect, locked_text[1].rect);
    assert_ne!(found_text[0].style.color, locked_text[1].style.color);
    assert!(media.height_end() < found_text[0].rect.origin.y);
    assert!(found_text[0].rect.height_end() <= rect.height_end());
}

#[test]
fn grid_reflows_at_the_column_threshold_and_keeps_partial_rows_aligned() {
    let mut scene = Scene::new(Size::new(400.0, 800.0));
    let theme = WgpuTheme::default();
    let cards = [LOCKED; 5];
    let layout = CollectionGridLayout {
        min_card_width: 100.0,
        gap: 10.0,
    };
    let origin = Point::new(5.0, 7.0);
    let wide = collection_grid(&mut scene, origin, 320.0, &cards, layout, &theme);
    assert_eq!(wide.len(), 5);
    assert_eq!(wide[0], Rect::new(origin, Size::new(100.0, 100.0)));
    assert_eq!(wide[2].width_end(), 325.0);
    assert_eq!(wide[3].origin, Point::new(5.0, 117.0));
    assert_eq!(wide[4].origin, Point::new(115.0, 117.0));
    assert_eq!(wide[4].size, wide[1].size);

    let narrower = collection_grid(&mut scene, origin, 319.0, &cards, layout, &theme);
    assert_eq!(narrower[1].width_end(), 324.0);
    assert_eq!(narrower[2].origin, Point::new(5.0, 171.5));

    let single = collection_grid(&mut scene, origin, 60.0, &cards, layout, &theme);
    assert_eq!(single[0].size, Size::new(60.0, 60.0));
    assert_eq!(single[4].origin, Point::new(5.0, 287.0));
}

#[test]
fn empty_or_unavailable_grid_emits_no_primitives() {
    let mut scene = Scene::new(Size::new(200.0, 200.0));
    let theme = WgpuTheme::default();
    let layout = CollectionGridLayout::default();
    let origin = Point::new(0.0, 0.0);
    assert!(collection_grid(&mut scene, origin, 200.0, &[], layout, &theme).is_empty());
    for width in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(collection_grid(&mut scene, origin, width, &[LOCKED], layout, &theme).is_empty());
    }
    assert!(scene.primitives.is_empty());
}

#[cfg(feature = "gpu-tests")]
#[test]
fn embedded_collection_grid_renders_image_and_texture_free_placeholder() {
    use crate::scene::ImageEncoding;
    use crate::types::Color;
    use crate::{EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer};
    use mikui_text::BitmapTextSystem;

    const WIDTH: u32 = 172;
    const HEIGHT: u32 = 80;
    let host = OffscreenRenderer::new(WIDTH, HEIGHT).expect("Vulkan offscreen adapter");
    assert_eq!(host.adapter_info().backend, wgpu::Backend::Vulkan);
    assert_eq!(host.adapter_info().device_type, wgpu::DeviceType::Cpu);
    host.clear(wgpu::Color::BLACK);
    let mut renderer = EmbeddedRenderer::new(
        host.device(),
        host.format(),
        EmbeddedColorSpace::EncodedUnorm,
    );
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[0, 255, 0, 255]).unwrap();
    }
    let found = CollectionCard {
        label: "Found",
        state: CollectionCardState::Found {
            source: ImageSource::Encoded {
                encoding: ImageEncoding::Png,
                bytes: png_bytes.into(),
                cache_key: 1,
            },
            natural_size: Size::new(1.0, 1.0),
            fit: ImageFit::Cover,
        },
    };
    let mut theme = WgpuTheme::dark();
    theme.tokens.surface_sunken = Color::rgba(0.0, 0.0, 1.0, 1.0);
    let mut scene = Scene::new(Size::new(WIDTH as f32, HEIGHT as f32));
    collection_grid(
        &mut scene,
        Point::new(0.0, 0.0),
        WIDTH as f32,
        &[found, LOCKED],
        CollectionGridLayout {
            min_card_width: 80.0,
            gap: 12.0,
        },
        &theme,
    );
    let mut encoder = host
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    renderer.render_into(
        host.device(),
        host.queue(),
        &mut encoder,
        host.view(),
        (WIDTH, HEIGHT),
        &scene,
        &BitmapTextSystem::new(),
    );
    host.queue().submit(Some(encoder.finish()));
    let pixels = host.read_rgba().expect("collection readback");
    let pixel = |x: u32, y: u32| {
        let index = ((y * WIDTH + x) * 4) as usize;
        &pixels[index..index + 4]
    };
    assert_eq!(pixel(40, 16), [0, 255, 0, 255]);
    assert_eq!(pixel(132, 16), [0, 0, 255, 255]);
    assert_eq!(pixel(86, 16), [0, 0, 0, 255]);
}
