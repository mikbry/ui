use mikui_core::components::{Button, Mikui, Table, TableCell, TableRow, Text, View};
use mikui_graphics::bridge::WgpuRendererRegistry;
use mikui_graphics::types::{Primitive, Size};
use mikui_graphics::walker::{walk_app_tree, WalkOptions, WalkOutput};
use mikui_text::{BitmapTextSystem, FontId, LayoutRun, TextSystem};

fn options(viewport: Size, system: &dyn TextSystem) -> WalkOptions<'_> {
    static EMPTY_SCROLL: std::sync::LazyLock<
        std::collections::HashMap<mikui_runtime::NodeId, f32>,
    > = std::sync::LazyLock::new(std::collections::HashMap::new);
    WalkOptions {
        viewport,
        theme: mikui_graphics::theme::WgpuTheme::light(),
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
        blend_space: mikui_graphics::components::BlendSpace::SrgbDirect,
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
fn command_focus_and_highlight_changes_refresh_cached_paint() {
    use mikui_core::components::{command::move_highlight, Command};
    use mikui_graphics::walker::{walk_app_tree_cached, WalkCache};

    let (mut tree, _) = Mikui::new()
        .child(Command::new().item("Apple").item("Banana"))
        .into_parts();
    let command = tree.get(tree.root()).unwrap().children[0];
    let query = tree.get(command).unwrap().children[0];
    let registry = WgpuRendererRegistry::with_defaults();
    let system = BitmapTextSystem::new();
    let mut options = options(Size::new(200.0, 160.0), &system);
    let mut cache = WalkCache::new();
    let (idle, _) = walk_app_tree_cached(&tree, &registry, &options, &mut cache).unwrap();
    let (_, stats) = walk_app_tree_cached(&tree, &registry, &options, &mut cache).unwrap();
    assert!(stats.reused > 0);

    options.focused_node = Some(query);
    let (focused, _) = walk_app_tree_cached(&tree, &registry, &options, &mut cache).unwrap();
    assert_eq!(focused, walk_app_tree(&tree, &registry, &options).unwrap());
    assert_ne!(focused.scene, idle.scene);

    assert!(move_highlight(&mut tree, query, 1));
    let (moved, _) = walk_app_tree_cached(&tree, &registry, &options, &mut cache).unwrap();
    assert_eq!(moved, walk_app_tree(&tree, &registry, &options).unwrap());
    assert_ne!(moved.scene, focused.scene);

    options.focused_node = None;
    let (blurred, _) = walk_app_tree_cached(&tree, &registry, &options, &mut cache).unwrap();
    assert_eq!(blurred, walk_app_tree(&tree, &registry, &options).unwrap());
    assert_eq!(blurred.scene, idle.scene);
}

const NONBREAKING_SPACES: [(char, &str); 3] = [
    ('\u{00a0}', "&nbsp;"),
    ('\u{202f}', "&#x202f;"),
    ('\u{2007}', "&#8199;"),
];

#[test]
fn rich_bitmap_nonbreaking_spaces_survive_layout_and_set_width_floors() {
    let system = BitmapTextSystem::new();
    let spaced = walk(Text::from_markup("A B"), &system, None, None, 15.0);
    assert_eq!(runs(&spaced).len(), 2);
    let walk_narrow = |app: &Mikui| {
        walk_app_tree(
            app.tree(),
            &WgpuRendererRegistry::with_defaults(),
            &options(Size::new(15.0, 160.0), &system),
        )
        .unwrap()
    };
    let rect = |output: &WalkOutput, node| {
        output
            .layouts
            .iter()
            .find(|item| item.node == node)
            .unwrap()
            .rect
    };

    for (space, entity) in NONBREAKING_SPACES {
        let literal = space.to_string();
        for source in [literal.as_str(), entity] {
            let leading = walk(
                Text::from_markup(&format!("<p>A</p><p>{source}<strong>B</strong></p>")),
                &system,
                None,
                None,
                15.0,
            );
            let leading_runs = runs(&leading);
            assert_eq!(leading_runs.len(), 2);
            let glyphs = &leading_runs[1].glyphs;
            assert_eq!(glyphs.len(), 2);
            assert_eq!(glyphs[0].fallback_char, Some(space));
            assert_eq!(glyphs[0].glyph_id, ' ' as u32);
            assert!(glyphs[0].x_advance_px > 0.0);
            assert_eq!(glyphs[1].x_px, glyphs[0].x_advance_px);

            let glued = walk(
                Text::from_markup(&format!("A{source}B")),
                &system,
                None,
                None,
                15.0,
            );
            let glued_runs = runs(&glued);
            assert_eq!(glued_runs.len(), 1);
            assert_eq!(glued_runs[0].glyphs.len(), 3);
            assert_eq!(glued_runs[0].glyphs[1].fallback_char, Some(space));
            assert!(spaced.layouts[0].rect.size.height > glued.layouts[0].rect.size.height);

            let text = || Text::from_markup(&format!("A{source}<small>B</small> C"));
            let flex = Mikui::new().child(
                View::new()
                    .class("flex")
                    .child(View::new().class("flex-col").child(text()))
                    .child(Text::new("X")),
            );
            let tree = flex.tree();
            let view = tree.get(tree.root()).unwrap().children[0];
            let flex_item = tree.get(view).unwrap().children[0];
            let row = walk_narrow(&flex);
            let row_runs = runs(&row);
            assert_eq!(row_runs.len(), 3);
            assert_eq!(
                row_runs[0].line_y_baseline_px,
                row_runs[1].line_y_baseline_px
            );
            assert!(row_runs[2].line_y_baseline_px > row_runs[1].line_y_baseline_px);
            let glued_width = row_runs[..2]
                .iter()
                .flat_map(|run| &run.glyphs)
                .map(|glyph| glyph.x_advance_px)
                .sum::<f32>();
            assert!((rect(&row, flex_item).size.width - glued_width).abs() < 0.001);

            let table = Mikui::new().child(
                Table::new().class("text-base").row(
                    TableRow::new()
                        .cell(TableCell::new().class("whitespace-normal").child(text()))
                        .cell(TableCell::text("X")),
                ),
            );
            let tree = table.tree();
            let table_node = tree.get(tree.root()).unwrap().children[0];
            let body = tree.get(table_node).unwrap().children[0];
            let row_node = tree.get(body).unwrap().children[0];
            let cells = &tree.get(row_node).unwrap().children;
            let table_layout = walk_narrow(&table);
            let first = rect(&table_layout, cells[0]);
            let second = rect(&table_layout, cells[1]);
            // The cell's default padding, 8 px on each inline side.
            assert!((first.size.width - (glued_width + 16.0)).abs() < 0.001);
            assert!((second.origin.x - first.width_end()).abs() < 0.001);
        }
    }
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
const LATO_ITALIC: &[u8] = include_bytes!("../../text/tests/fixtures/lato/Lato-Italic.ttf");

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

    let mut system = mikui_text::CompositeTextSystem::new();
    let regular = system.register_sfnt_face(REGULAR.into(), 0).unwrap();
    let bold = system.register_sfnt_face(BOLD.into(), 0).unwrap();
    let italic = italic.then(|| system.register_sfnt_face(LATO_ITALIC.into(), 0).unwrap());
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

#[cfg(feature = "slug")]
#[test]
fn rich_cff_styles_keep_outline_runs_through_slug_placement() {
    use mikui_graphics::slug_text::place_slug_run;
    use mikui_text::{CompositeTextSystem, TextRenderClass};
    use mikui_vector::{SlugBlobCache, SlugConfig};

    for (bytes, markup, glyph_count) in [
        (
            &include_bytes!("../../text/tests/fixtures/cff/MikuiSerifFixture-BoldItalic.otf")[..],
            "<strong><em>AV</em></strong><small>O</small>",
            3,
        ),
        (
            &include_bytes!("../../text/tests/fixtures/cff/MikuiCIDFixture-Regular.otf")[..],
            "<em>𠀋</em><small>日</small>",
            2,
        ),
    ] {
        let mut system = CompositeTextSystem::new();
        let font = system.register_sfnt_face(bytes.into(), 0).unwrap();
        let out = walk(Text::from_markup(markup), &system, Some(font), None, 200.0);
        let styled = runs(&out);
        assert_eq!(styled.len(), 2);
        assert_eq!(styled[0].line_y_baseline_px, styled[1].line_y_baseline_px);
        assert!(styled[1].font_size_px < styled[0].font_size_px);
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let mut placed = 0;
        for run in styled {
            assert_eq!(run.font_id, font);
            assert_eq!(run.render_class, TextRenderClass::Slug);
            let result = place_slug_run(
                &system,
                &mut cache,
                run,
                1.0,
                1.0,
                [0.0, 0.0],
                mikui_graphics::types::Color::rgb(1.0, 1.0, 1.0),
            );
            assert!(result.bitmap_fallback.is_empty());
            placed += result.glyphs.len();
        }
        assert_eq!(placed, glyph_count);
    }
}

#[cfg(feature = "slug")]
#[test]
fn rich_cached_walk_resolves_new_italic_face() {
    use mikui_graphics::walker::{walk_app_tree_cached, WalkCache};

    let (mut system, regular, _, _) = lato(false);
    let app = Mikui::new().child(Text::from_markup("<em>AV</em>"));
    let tree = app.tree();
    let registry = WgpuRendererRegistry::with_defaults();
    let mut cache = WalkCache::new();
    let viewport = Size::new(200.0, 160.0);
    {
        let options = WalkOptions {
            slug_font_id: Some(regular),
            ..options(viewport, &system)
        };
        walk_app_tree_cached(tree, &registry, &options, &mut cache).unwrap();
        let (warm, stats) = walk_app_tree_cached(tree, &registry, &options, &mut cache).unwrap();
        assert!(stats.reused > 0);
        assert_eq!(runs(&warm)[0].font_id, regular);
    }

    let italic = system.register_sfnt_face(LATO_ITALIC.into(), 0).unwrap();
    let revised_options = WalkOptions {
        slug_font_id: Some(regular),
        ..options(viewport, &system)
    };
    let fresh = walk_app_tree(tree, &registry, &revised_options).unwrap();
    let (cached, _) = walk_app_tree_cached(tree, &registry, &revised_options, &mut cache).unwrap();
    assert_eq!(runs(&fresh)[0].font_id, italic);
    assert_eq!(cached, fresh);

    let (reused, stats) =
        walk_app_tree_cached(tree, &registry, &revised_options, &mut cache).unwrap();
    assert!(stats.reused > 0);
    assert_eq!(reused, fresh);

    let (other, _, _, _) = lato(true);
    let other_options = WalkOptions {
        text_system: &other,
        ..revised_options
    };
    let other_fresh = walk_app_tree(tree, &registry, &other_options).unwrap();
    let (other_cached, _) =
        walk_app_tree_cached(tree, &registry, &other_options, &mut cache).unwrap();
    assert_eq!(runs(&other_fresh)[0].font_id, FontId::BITMAP);
    assert_eq!(other_cached, other_fresh);
}

#[cfg(feature = "slug")]
#[test]
fn rich_cached_walk_refreshes_after_policy_only_changes() {
    use mikui_graphics::walker::{walk_app_tree_cached, WalkCache};
    use mikui_text::CompositeTextSystem;

    let mut system = CompositeTextSystem::new();
    let primary = system
        .register_sfnt_face(
            include_bytes!("../../text/tests/fixtures/cff/MikuiSerifFixture-BoldItalic.otf")
                .as_slice()
                .into(),
            0,
        )
        .unwrap();
    let secondary = system
        .register_sfnt_face(
            include_bytes!("../../text/tests/fixtures/cff/MikuiCIDFixture-Regular.otf")
                .as_slice()
                .into(),
            0,
        )
        .unwrap();
    let app = Mikui::new().child(Text::from_markup("<em>A𠀋🦀V</em>"));
    let tree = app.tree();
    let registry = WgpuRendererRegistry::with_defaults();
    let mut cache = WalkCache::new();
    let viewport = Size::new(300.0, 160.0);
    let initial = {
        let options = WalkOptions {
            slug_font_id: Some(primary),
            ..options(viewport, &system)
        };
        walk_app_tree_cached(tree, &registry, &options, &mut cache).unwrap();
        let (warm, stats) = walk_app_tree_cached(tree, &registry, &options, &mut cache).unwrap();
        assert!(stats.reused > 0);
        assert_eq!(
            runs(&warm)
                .iter()
                .map(|run| run.font_id)
                .collect::<Vec<_>>(),
            [primary, FontId::BITMAP, primary]
        );
        warm
    };

    // Both faces already exist: only the policy changes between cached walks.
    for chain in [&[secondary][..], &[][..]] {
        system.set_fallback_chain(primary, chain).unwrap();
        let options = WalkOptions {
            slug_font_id: Some(primary),
            ..options(viewport, &system)
        };
        let fresh = walk_app_tree(tree, &registry, &options).unwrap();
        let (cached, _) = walk_app_tree_cached(tree, &registry, &options, &mut cache).unwrap();
        assert_eq!(cached, fresh);
        if chain.is_empty() {
            assert_eq!(cached, initial);
        } else {
            assert_ne!(cached.scene, initial.scene);
            assert_eq!(
                runs(&cached)
                    .iter()
                    .map(|run| run.font_id)
                    .collect::<Vec<_>>(),
                [primary, secondary, FontId::BITMAP, primary]
            );
        }
        let (warm, stats) = walk_app_tree_cached(tree, &registry, &options, &mut cache).unwrap();
        assert!(stats.reused > 0);
        assert_eq!(warm, fresh);
    }
    assert_eq!(system.font_generation(primary), Some(0));
    assert_eq!(system.font_generation(secondary), Some(0));
}

#[cfg(feature = "gpu-tests")]
#[test]
fn rich_text_embedded_frame_renders_styles_and_breaks() {
    use mikui_graphics::render::embedded::{EmbeddedColorSpace, EmbeddedRenderer};
    use mikui_graphics::render::offscreen::OffscreenRenderer;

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
    let mut render_frame = |markup: &str, class: &str, width| {
        let mut out = walk(
            Text::from_markup(markup).class(class),
            &system,
            regular,
            bold,
            width,
        );
        // Keep the frame's pixel scale fixed when varying the layout width.
        out.scene.viewport.width = 160.0;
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
    let mut frame = |markup| render_frame(markup, "text-center", 160.0);
    let base = frame("AV");
    let bold = frame("<strong>AV</strong>");
    let italic = frame("<em>AV</em>");
    assert_eq!(base, frame("<span>AV</span>"));
    assert_eq!(base, frame("<unknown>AV</unknown>"));
    assert_eq!(bold, frame("<b>AV</b>"));
    assert_eq!(bold, frame("<strong title=path/>AV</strong>"));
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

    let first_ink_x = |rgba: &[u8]| {
        rgba.chunks_exact(160 * 4)
            .filter_map(|row| row.chunks_exact(4).position(|pixel| pixel[0] < 240))
            .min()
            .unwrap()
    };
    let plain_x = first_ink_x(&render_frame("X", "text-2xl", 160.0));
    for (space, entity) in NONBREAKING_SPACES {
        let leading = render_frame(&format!("{space}X"), "text-2xl", 15.0);
        assert!(first_ink_x(&leading) > plain_x, "{space:?}");
        assert!(leading == render_frame(&format!("{entity}X"), "text-2xl", 160.0));
        assert!(
            render_frame(&format!("A{space}V"), "text-2xl", 15.0)
                == render_frame(&format!("A{entity}V"), "text-2xl", 160.0),
            "{space:?} should keep both painted glyphs on the same line"
        );
    }
    assert!(
        render_frame("A V", "text-2xl", 15.0) != render_frame("A V", "text-2xl", 160.0),
        "a regular space should allow the painted glyphs to wrap"
    );
}
