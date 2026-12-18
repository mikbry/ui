//! Isolated native #583 smoke, with no dependency on parity fixture files.
//! cargo run -p wgpu-screenshot --features offscreen --bin aspect-ratio-screenshot
//! Saves target/aspect-ratio-native.png and checks six painted frame bounds.

#[cfg(not(feature = "offscreen"))]
fn main() {
    eprintln!("Enable --features offscreen to capture Aspect Ratio.");
}

#[cfg(feature = "offscreen")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use mikui_core::components::{AspectRatio, Mikui, Text, View};
    use mikui_graphics::{BlendSpace, Size, WalkOptions, WgpuRendererRegistry, WgpuTheme};
    use mikui_text::BitmapTextSystem;

    let mut column = View::new().class("flex flex-col gap-4");
    for constraint in ["w-40", "w-20"] {
        for (w, h) in [(16, 9), (1, 1), (9, 16)] {
            column = column.child(
                View::new().class(constraint).child(
                    AspectRatio::new()
                        .ratio(w, h)
                        .class("bg-accent")
                        .child(Text::new(format!("{w}:{h}"))),
                ),
            );
        }
    }
    let app = Mikui::new().child(column);
    let text = BitmapTextSystem::new();
    let out = mikui_graphics::walk_app_tree(
        app.tree(),
        &WgpuRendererRegistry::with_defaults(),
        &WalkOptions {
            viewport: Size::new(320.0, 1000.0),
            theme: WgpuTheme::default(),
            text_system: &text,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: false,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &Default::default(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        },
    )?;
    let offscreen =
        mikui_graphics::OffscreenRenderer::with_backends(wgpu::Backends::PRIMARY, 320, 1000)?;
    eprintln!("Aspect Ratio adapter: {:?}", offscreen.adapter_info());
    let pixels = mikui_graphics::capture_scene_rgba(&offscreen, &out.scene, &text, None)?;
    let sample = |x: usize, y: usize| &pixels[(y * 320 + x) * 4..(y * 320 + x + 1) * 4];
    let mut frames = 0;
    for layout in &out.layouts {
        let Some(node) = app.tree().get(layout.node) else {
            continue;
        };
        let mikui_runtime::NodeKind::View(props) = &node.kind else {
            continue;
        };
        let Some(ratio) = props.aspect_ratio else {
            continue;
        };
        let rect = layout.rect;
        assert!((rect.size.height - ratio.height_for_width(rect.size.width)).abs() < 0.001);
        let right = (rect.origin.x + rect.size.width) as usize;
        let bottom = (rect.origin.y + rect.size.height) as usize;
        assert_ne!(
            sample(right - 2, bottom - 2),
            sample(right + 2, bottom - 2),
            "painted right edge"
        );
        assert_ne!(
            sample(right - 2, bottom - 2),
            sample(right - 2, bottom + 2),
            "painted bottom edge"
        );
        frames += 1;
    }
    assert_eq!(frames, 6);
    let file = std::fs::File::create("target/aspect-ratio-native.png")?;
    let mut encoder = png::Encoder::new(file, 320, 1000);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&pixels)?;
    println!("PASS: six constrained frames, painted edges; target/aspect-ratio-native.png");
    Ok(())
}
