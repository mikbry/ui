use mikui_core::components::{Button, Mikui, Text, View};
use mikui_text::{BitmapTextSystem, FontId, LayoutRun, TextSystem};
use mikui_wgpu::bridge::WgpuRendererRegistry;
use mikui_wgpu::types::{Primitive, Size};
use mikui_wgpu::walker::{walk_app_tree, WalkOptions, WalkOutput};

fn options(viewport: Size, system: &dyn TextSystem) -> WalkOptions<'_> {
    static EMPTY_SCROLL: std::sync::LazyLock<
        std::collections::HashMap<mikui_runtime::NodeId, f32>,
    > = std::sync::LazyLock::new(std::collections::HashMap::new);
    WalkOptions {
        viewport,
        theme: mikui_wgpu::theme::WgpuTheme::light(),
        text_system: system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &EMPTY_SCROLL,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: mikui_wgpu::components::BlendSpace::SrgbDirect,
    }
}

fn walk(
    text: Text,
    system: &dyn TextSystem,
    regular: Option<FontId>,
    bold: Option<FontId>,
    width: f32,
) -> WalkOutput {
    let app = Mikui::new().child(text);
    walk_app_tree(
        app.tree(),
        &WgpuRendererRegistry::with_defaults(),
        &WalkOptions {
            slug_font_id: regular,
            slug_font_id_bold: bold,
            ..options(Size::new(width, 160.0), system)
        },
    )
    .unwrap()
}

fn runs(out: &WalkOutput) -> Vec<&LayoutRun> {
    out.scene
        .primitives
        .iter()
        .filter_map(|p| match p {
            Primitive::PositionedText { run, .. } => Some(run.as_ref()),
            _ => None,
        })
        .collect()
}

#[test]
fn rich_bitmap_wrap_and_breaks_set_the_following_buttons_hit_bounds() {
    let system = BitmapTextSystem::new();
    let app = Mikui::new().child(
        View::new()
            .child(
                Text::from_markup("<p>AA<small> AA</small><br>AA</p><p>AA</p>").class("text-2xl"),
            )
            .child(Button::new("Next").on_press(|| {})),
    );
    let out = walk_app_tree(
        app.tree(),
        &WgpuRendererRegistry::with_defaults(),
        &options(Size::new(54.0, 240.0), &system),
    )
    .unwrap();
    let view = app.tree().get(app.tree().root()).unwrap().children[0];
    let children = &app.tree().get(view).unwrap().children;
    let text = out
        .layouts
        .iter()
        .find(|item| item.node == children[0])
        .unwrap()
        .rect;
    let next = out
        .hit_tests
        .iter()
        .find(|hit| hit.node == children[1])
        .unwrap();
    assert!((next.rect.origin.y - text.height_end()).abs() < 0.001);
    let runs = runs(&out);
    assert_eq!(runs.len(), 4);
    assert!(runs[1].font_size_px < runs[0].font_size_px);
    assert!(runs[1].line_y_baseline_px > runs[0].line_y_baseline_px);
    assert!(runs[2].line_y_baseline_px > runs[1].line_y_baseline_px);
    assert!(
        runs[3].line_y_baseline_px - runs[2].line_y_baseline_px
            > runs[2].line_y_baseline_px - runs[1].line_y_baseline_px
    );
    assert!(runs
        .iter()
        .all(|run| run.line_y_baseline_px <= text.size.height));
    let plain = walk(Text::new("<b>AV</b>"), &system, None, None, 100.0);
    assert!(
        matches!(&plain.scene.primitives[..], [Primitive::Text(t)] if t.content == "<b>AV</b>")
    );
}

#[cfg(feature = "slug")]
fn lato(
    italic: bool,
) -> (
    mikui_text::CompositeTextSystem,
    FontId,
    FontId,
    Option<FontId>,
) {
    const REGULAR: &[u8] = include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf");
    const BOLD: &[u8] = include_bytes!("../../text/tests/fixtures/lato/Lato-Bold.ttf");
    const ITALIC: &[u8] = include_bytes!("../../text/tests/fixtures/lato/Lato-Italic.ttf");

    let mut system = mikui_text::CompositeTextSystem::new();
    let regular = system.register_sfnt_face(REGULAR.into(), 0).unwrap();
    let bold = system.register_sfnt_face(BOLD.into(), 0).unwrap();
    let italic = italic.then(|| system.register_sfnt_face(ITALIC.into(), 0).unwrap());
    (system, regular, bold, italic)
}

#[cfg(feature = "slug")]
#[test]
fn rich_slug_uses_authored_advances_and_shares_a_baseline() {
    let (system, regular, bold, italic) = lato(true);
    let italic = italic.unwrap();
    let out = walk(
        Text::from_markup("<span>AV</span><strong>AV</strong><small>AV</small><em>AV</em>")
            .class("text-center"),
        &system,
        Some(regular),
        None,
        200.0,
    );
    let styled = runs(&out);
    assert_eq!(
        styled.iter().map(|run| run.font_id).collect::<Vec<_>>(),
        [regular, bold, regular, italic]
    );
    let size = styled[0].font_size_px;
    assert!((styled[2].font_size_px - size * 0.8).abs() < 0.001);
    let expected_advances = styled
        .iter()
        .map(|run| {
            system.layout(
                "AV",
                &mikui_text::LayoutSpec {
                    font_id: run.font_id,
                    font_size_px: run.font_size_px,
                    ..Default::default()
                },
                None,
            )[0]
            .glyphs
            .iter()
            .map(|g| g.x_advance_px)
            .sum::<f32>()
        })
        .collect::<Vec<_>>();
    assert!((expected_advances[0] - expected_advances[1]).abs() > 0.01);
    let width: f32 = expected_advances.iter().sum();
    let mut pen = (out.layouts[0].rect.size.width - width) / 2.0;
    for (run, advance) in styled.iter().zip(expected_advances) {
        assert_eq!(run.glyphs.len(), 2);
        assert!((run.origin_x_px - pen).abs() < 0.001);
        assert_eq!(run.line_y_baseline_px, styled[0].line_y_baseline_px);
        pen += advance;
    }

    let (system, regular, bold, _) = lato(false);
    let out = walk(
        Text::from_markup("<i>AV</i><b><em>AV</em></b>"),
        &system,
        Some(regular),
        Some(bold),
        200.0,
    );
    assert_eq!(
        runs(&out).iter().map(|run| run.font_id).collect::<Vec<_>>(),
        [regular, bold]
    );
}

#[cfg(feature = "gpu-tests")]
#[test]
fn rich_text_embedded_frame_renders_styles_and_breaks() {
    use mikui_wgpu::render::embedded::{EmbeddedColorSpace, EmbeddedRenderer};
    use mikui_wgpu::render::offscreen::OffscreenRenderer;

    #[cfg(feature = "slug")]
    let (system, regular, bold) = {
        let (system, regular, bold, _) = lato(true);
        (system, Some(regular), Some(bold))
    };
    #[cfg(not(feature = "slug"))]
    let (system, regular, bold) = (BitmapTextSystem::new(), None, None);
    let host = OffscreenRenderer::new(160, 160).unwrap();
    let mut renderer = EmbeddedRenderer::new(
        host.device(),
        host.format(),
        EmbeddedColorSpace::EncodedUnorm,
    );
    let mut frame = |markup| {
        let out = walk(
            Text::from_markup(markup).class("text-3xl text-center"),
            &system,
            regular,
            bold,
            160.0,
        );
        host.clear(wgpu::Color::WHITE);
        let mut encoder = host.device().create_command_encoder(&Default::default());
        renderer.render_into(
            host.device(),
            host.queue(),
            &mut encoder,
            host.view(),
            (160, 160),
            &out.scene,
            &system,
        );
        host.queue().submit([encoder.finish()]);
        host.read_rgba().unwrap()
    };
    let base = frame("AV");
    let bold = frame("<strong>AV</strong>");
    let italic = frame("<em>AV</em>");
    assert_eq!(base, frame("<span>AV</span>"));
    assert_eq!(base, frame("<unknown>AV</unknown>"));
    assert_eq!(bold, frame("<b>AV</b>"));
    assert_eq!(italic, frame("<i>AV</i>"));
    #[cfg(feature = "slug")]
    {
        assert_ne!(bold, base);
        assert_ne!(italic, base);
    }
    #[cfg(not(feature = "slug"))]
    {
        assert_eq!(bold, base);
        assert_eq!(italic, base);
    }
    assert_ne!(frame("<small>AV</small>"), base);

    let breaks = frame("<p>AV<br>AV</p><p>AV</p>");
    let lit: Vec<_> = breaks
        .chunks_exact(160 * 4)
        .map(|row| row.chunks_exact(4).any(|p| p[0] < 240))
        .collect();
    let bands: Vec<_> = lit
        .iter()
        .enumerate()
        .filter_map(|(i, &ink)| (ink && (i == 0 || !lit[i - 1])).then_some(i))
        .collect();
    assert_eq!(bands.len(), 3);
    assert_eq!(bands[2] - bands[1], 2 * (bands[1] - bands[0]));
}
