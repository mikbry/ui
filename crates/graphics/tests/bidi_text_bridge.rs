//! Guarded #812 planner -> retained measure/paint, independent pinned oracles.
#![cfg(feature = "opentype-shaping")]

use mikui_graphics::bidi_text::{prepare_bidi_text, BidiTextError};
use mikui_graphics::latin_text::LatinTextError;
#[cfg(any(
    feature = "slug",
    all(feature = "gpu-tests", not(target_arch = "wasm32"))
))]
use mikui_graphics::{Color, Primitive, Scene};
use mikui_graphics::{Point, Rect, Size};
use mikui_text::shaping::opentype::bidi::ParagraphDirection;
use mikui_text::{CompositeTextSystem, LayoutSpec, TextSystem};
use std::sync::Arc;

const FONT: &[u8] = include_bytes!("../../text/tests/fixtures/amiri/Amiri-Regular.ttf");
const MIXED: &str = "éffi (سَلَام) 12 z";
#[cfg(any(feature = "slug", all(feature = "winit", not(target_arch = "wasm32"))))]
const MIRRORED: &str = "س(ب) 12 z";
#[cfg(feature = "slug")]
const CASES: &[(&str, &str)] = &[
    (
        MIXED,
        include_str!("../../text/tests/fixtures/amiri/mixed.shaping.txt"),
    ),
    (
        MIRRORED,
        include_str!("../../text/tests/fixtures/amiri/mirrored.shaping.txt"),
    ),
];
fn setup(size: f32) -> (Arc<CompositeTextSystem>, LayoutSpec, mikui_text::FontId) {
    let mut system = CompositeTextSystem::new();
    // Deliberately different first face and metrics; no Latin fragment escapes
    // when Arabic makes Lato fail the whole-input contract.
    let lato = system
        .register_sfnt_face(
            Arc::from(include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf").as_slice()),
            0,
        )
        .unwrap();
    let font_id = system.register_sfnt_face(Arc::from(FONT), 0).unwrap();
    (
        Arc::new(system),
        LayoutSpec {
            font_id,
            font_size_px: size,
            line_height_px: 80.0,
            ..Default::default()
        },
        lato,
    )
}

fn label_options(system: &dyn TextSystem) -> mikui_graphics::WalkOptions<'_> {
    static EMPTY: std::sync::LazyLock<std::collections::HashMap<mikui_runtime::NodeId, f32>> =
        std::sync::LazyLock::new(std::collections::HashMap::new);
    mikui_graphics::WalkOptions {
        viewport: Size::new(512.0, 192.0),
        theme: mikui_graphics::theme::WgpuTheme::light(),
        text_system: system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &EMPTY,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: mikui_graphics::components::BlendSpace::SrgbDirect,
    }
}

fn assert_label_fallback(
    tree: &mikui_runtime::AppTree,
    options: &mikui_graphics::WalkOptions<'_>,
    system: Arc<CompositeTextSystem>,
    candidates: &[mikui_text::FontId],
    scope: mikui_graphics::retained_label::RootLabelScope,
) {
    use mikui_graphics::retained_label::walk_root_label;
    let registry = mikui_graphics::WgpuRendererRegistry::with_defaults();
    let epoch = tree.epoch();
    let revision = system.font_registry_revision();
    let ordinary =
        mikui_graphics::walker::walk_app_tree_with_snapshot(tree, &registry, options).unwrap();
    let result = walk_root_label(
        tree,
        &registry,
        options,
        system.clone(),
        candidates,
        ParagraphDirection::Auto,
        scope,
    )
    .unwrap();
    assert!(result.shaped.is_none());
    assert_eq!(
        result.walk, ordinary.0,
        "complete measurement AND paint fallback"
    );
    for node in ordinary.0.layouts {
        assert_eq!(
            result.snapshot.layout.get(node.node),
            ordinary.1.layout.get(node.node)
        );
    }
    assert_eq!(tree.epoch(), epoch);
    assert_eq!(system.font_registry_revision(), revision);
}

#[test]
fn ordinary_label_negative_controls_select_complete_original_walk() {
    use mikui_core::components::{Label, Mikui, Text, View};
    use mikui_graphics::retained_label::RootLabelScope;
    use mikui_text::HintingMode;
    let (system, spec, lato) = setup(23.0);
    for source in [
        MIXED,
        "aאבz",
        "a🦀z",
        "a\nz",
        "",
        " ",
        "a\u{a0}",
        "a\tb",
        "ب\u{200d}ت",
        "a\u{064e}",
        "ب\u{301}",
        "\u{2067}\u{2069}",
    ] {
        for class in [
            "p-4 text-center",
            "p-4 font-bold",
            "p-4 tracking-tight",
            "p-4 border",
            "p-4 h-4",
            "p-4 w-4",
            "p-4 sm:hidden",
            "p-4 unknown",
        ] {
            let app = Mikui::new().child(Label::new(source).class(class));
            assert_label_fallback(
                app.tree(),
                &label_options(&*system),
                system.clone(),
                &[spec.font_id],
                RootLabelScope::default(),
            );
        }
        if source != MIXED || !cfg!(feature = "slug") {
            let app = Mikui::new().child(Label::new(source).class("p-4"));
            assert_label_fallback(
                app.tree(),
                &label_options(&*system),
                system.clone(),
                &[spec.font_id],
                RootLabelScope::default(),
            );
        }
    }
    let app = Mikui::new().child(Label::new(MIXED).class("p-4"));
    for scope in [
        RootLabelScope {
            device_pixel_ratio: 2.0,
            ..Default::default()
        },
        RootLabelScope {
            device_pixel_ratio: f32::NAN,
            ..Default::default()
        },
        RootLabelScope {
            hinting: HintingMode::Light,
            ..Default::default()
        },
        RootLabelScope {
            clip: Some(Rect::new(Point::new(0.0, 0.0), Size::new(9999.0, 9999.0))),
            ..Default::default()
        },
    ] {
        assert_label_fallback(
            app.tree(),
            &label_options(&*system),
            system.clone(),
            &[spec.font_id],
            scope,
        );
    }
    for candidates in [&[][..], &[lato][..], &[mikui_text::FontId::BITMAP][..]] {
        assert_label_fallback(
            app.tree(),
            &label_options(&*system),
            system.clone(),
            candidates,
            RootLabelScope::default(),
        );
    }
    let (other, _, _) = setup(23.0);
    assert_label_fallback(
        app.tree(),
        &label_options(&*other),
        system.clone(),
        &[spec.font_id],
        RootLabelScope::default(),
    );
    for viewport in [Size::new(50.0, 192.0), Size::new(512.0, 20.0)] {
        let options = mikui_graphics::WalkOptions {
            viewport,
            ..label_options(&*system)
        };
        assert_label_fallback(
            app.tree(),
            &options,
            system.clone(),
            &[spec.font_id],
            RootLabelScope::default(),
        );
    }
    // Root and child scopes each independently force complete fallback.
    for root_scope in [true, false] {
        let (mut tree, _) = Mikui::new()
            .child(Label::new(MIXED).class("p-4"))
            .into_parts();
        let node = if root_scope {
            tree.root()
        } else {
            tree.get(tree.root()).unwrap().children[0]
        };
        for transform in [
            mikui_runtime::Transform {
                rotation: 0.1,
                ..Default::default()
            },
            mikui_runtime::Transform {
                scale: 2.0,
                ..Default::default()
            },
            mikui_runtime::Transform {
                opacity: 0.5,
                ..Default::default()
            },
        ] {
            tree.get_mut(node).unwrap().transform = transform;
            assert_label_fallback(
                &tree,
                &label_options(&*system),
                system.clone(),
                &[spec.font_id],
                RootLabelScope::default(),
            );
        }
    }
    for app in [
        Mikui::new().child(View::new().class("p-4").child(Label::new(MIXED))),
        Mikui::new()
            .child(Label::new(MIXED))
            .child(Text::new("sibling")),
        Mikui::new().child(Text::from_markup("<b>rich</b>").class("p-4")),
    ] {
        assert_label_fallback(
            app.tree(),
            &label_options(&*system),
            system.clone(),
            &[spec.font_id],
            RootLabelScope::default(),
        );
    }
}

#[test]
fn guarded_refusal_preserves_original_source_registry_and_bitmap_degradation() {
    let (system, spec, lato) = setup(23.0);
    let revision = system.font_registry_revision();
    let before = system.layout(MIXED, &spec, Some(40.0));
    let auto = ParagraphDirection::Auto;
    assert!(matches!(
        prepare_bidi_text(
            system.clone(),
            MIXED,
            &spec,
            None,
            Some(Rect::new(Point::new(0.0, 0.0), Size::new(10000.0, 10000.0))),
            &[spec.font_id],
            auto
        ),
        Err(BidiTextError::Paint(LatinTextError::Clipping))
    ));
    #[cfg(not(feature = "slug"))]
    assert!(matches!(
        prepare_bidi_text(
            system.clone(),
            MIXED,
            &spec,
            None,
            None,
            &[spec.font_id],
            auto
        ),
        Err(BidiTextError::Paint(LatinTextError::Renderer))
    ));
    #[cfg(feature = "slug")]
    {
        assert!(
            prepare_bidi_text(system.clone(), MIXED, &spec, None, None, &[lato], auto).is_err()
        );
        for source in [
            "aאבz",
            "a🦀z",
            "ب\u{200d}ت",
            "ب\u{200f}ت",
            "a\tb",
            "a\u{064e}",
            "ب\u{301}",
            "a\nz",
            "a\n",
            "",
            "\u{2067}\u{2069}",
            " ",
            "a\u{a0}",
        ] {
            assert!(
                prepare_bidi_text(
                    system.clone(),
                    source,
                    &spec,
                    None,
                    None,
                    &[spec.font_id],
                    auto
                )
                .is_err(),
                "{source:?}"
            );
        }
        assert!(prepare_bidi_text(
            system.clone(),
            MIXED,
            &spec,
            Some(10000.0),
            None,
            &[spec.font_id],
            auto
        )
        .is_err());
        let bridge = prepare_bidi_text(
            system.clone(),
            MIXED,
            &spec,
            None,
            None,
            &[lato, spec.font_id],
            auto,
        )
        .unwrap();
        assert!(bridge
            .layout()
            .measured()
            .runs
            .iter()
            .all(|r| r.font_id == spec.font_id));
        assert_eq!(bridge.layout().source(), MIXED);
        for (origin, size) in [
            (Point::new(-100.0, 40.0), Size::new(512.0, 192.0)),
            (Point::new(16.0, -100.0), Size::new(512.0, 192.0)),
            (Point::new(16.0, 40.0), Size::new(40.0, 192.0)),
            (Point::new(16.0, 40.0), Size::new(512.0, 40.0)),
            (Point::new(f32::NAN, 40.0), Size::new(512.0, 192.0)),
        ] {
            assert!(matches!(
                bridge.scene(origin, size, Color::rgb(0.0, 0.0, 0.0)),
                Err(BidiTextError::Paint(LatinTextError::Clipping))
            ));
        }
    }
    let _ = lato;
    assert_eq!(system.layout(MIXED, &spec, Some(40.0)), before);
    assert_eq!(system.font_registry_revision(), revision);
    let bitmap = system.layout(MIXED, &LayoutSpec::default(), None);
    assert!(bitmap
        .iter()
        .all(|r| r.font_id == mikui_text::FontId::BITMAP));
    assert_eq!(
        bitmap.iter().map(|r| r.glyphs.len()).sum::<usize>(),
        MIXED.chars().count()
    );
}

#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
mod view_host {
    use super::*;
    use mikui_core::components::{Label, Mikui, Text, View};
    use mikui_graphics::retained_label::{RetainedViewLabel, RetainedViewLabels, RootLabelScope};
    use mikui_graphics::{WgpuApp, WgpuRendererRegistry};
    use mikui_text::HintingMode;
    use std::{cell::RefCell, rc::Rc};

    pub(super) fn tree() -> Mikui {
        Mikui::new().child(
            View::new()
                .class("flex flex-col p-4 gap-2 text-muted-foreground")
                .child(Text::new("ordinary sibling"))
                .child(Label::new(MIXED).class("p-4")),
        )
    }

    #[cfg(feature = "slug")]
    pub(super) fn multiple_tree() -> Mikui {
        Mikui::new().child(
            View::new()
                .class("flex flex-col p-4 gap-2 text-muted-foreground")
                .child(Label::new(MIXED).class("px-2"))
                .child(Text::new("unsupported aאבz"))
                .child(Text::new(MIRRORED).class("text-xl leading-none")),
        )
    }

    pub(super) fn nested_tree() -> Mikui {
        Mikui::new().child(
            View::new()
                .class("flex flex-col p-4 gap-2 text-muted-foreground")
                .child(
                    View::new().class("py-2").child(
                        View::new()
                            .class("flex flex-col gap-1 px-2")
                            .child(Label::new(MIXED).class("px-2"))
                            .child(Text::new("unsupported aאבz")),
                    ),
                )
                .child(View::new().class("p-1"))
                .child(
                    View::new()
                        .class("px-4")
                        .child(Text::new(MIRRORED).class("text-xl leading-none")),
                ),
        )
    }

    pub(super) fn nested_leaves(app: &WgpuApp) -> [mikui_runtime::NodeId; 3] {
        let [left, _, right] = children(app).try_into().unwrap();
        let core = app.core().unwrap().borrow();
        let tree = core.tree();
        let inner = tree.get(left).unwrap().children[0];
        let &[first, middle] = tree.get(inner).unwrap().children.as_slice() else {
            panic!("two labels in first branch");
        };
        [first, middle, tree.get(right).unwrap().children[0]]
    }

    pub(super) fn multiple_request(
        system: &Arc<CompositeTextSystem>,
        faces: [mikui_text::FontId; 2],
    ) -> RetainedViewLabels {
        RetainedViewLabels {
            system: system.clone(),
            candidates: faces.to_vec(),
            direction: ParagraphDirection::Auto,
            scope: RootLabelScope::default(),
        }
    }

    pub(super) fn setup_app(
        core: Mikui,
        system: &Arc<CompositeTextSystem>,
    ) -> Rc<RefCell<WgpuApp>> {
        let mut app = WgpuApp::with_app_tree_and_text_system(
            core,
            WgpuRendererRegistry::with_defaults(),
            system.clone(),
        );
        app.set_surface_size(512, 192, 1.0);
        Rc::new(RefCell::new(app))
    }

    pub(super) fn children(app: &WgpuApp) -> Vec<mikui_runtime::NodeId> {
        let core = app.core().unwrap().borrow();
        let tree = core.tree();
        let view = tree.get(tree.root()).unwrap().children[0];
        tree.get(view).unwrap().children.clone()
    }

    pub(super) fn request(
        app: &WgpuApp,
        system: &Arc<CompositeTextSystem>,
        faces: [mikui_text::FontId; 2],
    ) -> RetainedViewLabel {
        RetainedViewLabel {
            node: children(app)[1],
            system: system.clone(),
            candidates: faces.to_vec(),
            direction: ParagraphDirection::Auto,
            scope: RootLabelScope::default(),
        }
    }

    fn assert_fallback(app: &Rc<RefCell<WgpuApp>>, request: RetainedViewLabel) {
        let (_, baseline) = WgpuApp::update_owner_frame(
            app,
            || {},
            || {
                app.borrow_mut().set_retained_view_label(None);
            },
        );
        let (ordinary, hits) = {
            let app = app.borrow();
            (app.scene().clone(), app.hit_test_entries().to_vec())
        };
        let (_, fallback) = WgpuApp::update_owner_frame(
            app,
            || {},
            || {
                app.borrow_mut().set_retained_view_label(Some(request));
            },
        );
        let app = app.borrow();
        assert!(app.shaped_view_label().is_none());
        assert_eq!(app.scene(), &ordinary);
        assert_eq!(app.hit_test_entries(), hits);
        let baseline = baseline.unwrap();
        let fallback = fallback.unwrap();
        assert_eq!(baseline.focused_node, fallback.focused_node);
        for id in app
            .core()
            .unwrap()
            .borrow()
            .tree()
            .nodes()
            .map(|node| node.id)
        {
            assert_eq!(baseline.layout.get(id), fallback.layout.get(id));
            assert_eq!(
                baseline.layout.text_content_width_px(id),
                fallback.layout.text_content_width_px(id)
            );
        }
    }

    #[test]
    fn host_view_refusals_return_the_complete_ordinary_frame() {
        let (system, spec, lato) = setup(14.0);
        let app = setup_app(tree(), &system);
        let accept = request(&app.borrow(), &system, [lato, spec.font_id]);

        for scope in [
            RootLabelScope {
                device_pixel_ratio: 2.0,
                ..Default::default()
            },
            RootLabelScope {
                hinting: HintingMode::Light,
                ..Default::default()
            },
            RootLabelScope {
                clip: Some(Rect::new(Point::new(0.0, 0.0), Size::new(512.0, 192.0))),
                ..Default::default()
            },
        ] {
            assert_fallback(
                &app,
                RetainedViewLabel {
                    scope,
                    ..accept.clone()
                },
            );
        }
        let (other, _, _) = setup(14.0);
        assert_fallback(
            &app,
            RetainedViewLabel {
                system: other,
                ..accept.clone()
            },
        );
        assert_fallback(
            &app,
            RetainedViewLabel {
                candidates: vec![lato],
                ..accept.clone()
            },
        );
        for (width, height, scale) in [(68, 192, 1.0), (512, 52, 1.0), (1024, 384, 2.0)] {
            app.borrow_mut().set_surface_size(width, height, scale);
            assert_fallback(&app, accept.clone());
        }
        app.borrow_mut().set_surface_size(512, 192, 1.0);
        let core = app.borrow().core().unwrap().clone();
        let view = {
            let core = core.borrow();
            let tree = core.tree();
            tree.get(tree.root()).unwrap().children[0]
        };
        let sibling = children(&app.borrow())[0];
        for node in [view, sibling, accept.node] {
            for transform in [
                mikui_runtime::Transform {
                    rotation: 0.1,
                    ..Default::default()
                },
                mikui_runtime::Transform {
                    opacity: 0.5,
                    ..Default::default()
                },
            ] {
                core.borrow_mut()
                    .tree_mut()
                    .get_mut(node)
                    .unwrap()
                    .transform = transform;
                assert_fallback(&app, accept.clone());
            }
            core.borrow_mut()
                .tree_mut()
                .get_mut(node)
                .unwrap()
                .transform = Default::default();
        }
        assert!(core.borrow_mut().tree_mut().set_text(accept.node, "aאבz"));
        assert_fallback(&app, accept);

        for core in [
            Mikui::new().child(
                View::new()
                    .class("p-4 sm:p-8")
                    .child(Text::new("sibling"))
                    .child(Label::new(MIXED)),
            ),
            Mikui::new().child(
                View::new()
                    .child(View::new().class("p-4 bg-card").child(Text::new("sibling")))
                    .child(Label::new(MIXED)),
            ),
            Mikui::new().child(
                View::new()
                    .class("p-4")
                    .child(Text::from_markup("<b>rich sibling</b>"))
                    .child(Label::new(MIXED)),
            ),
        ] {
            let app = setup_app(core, &system);
            let request = request(&app.borrow(), &system, [lato, spec.font_id]);
            assert_fallback(&app, request);
        }
    }

    #[cfg(not(feature = "slug"))]
    #[test]
    fn bitmap_only_host_view_uses_ordinary_measurement_and_paint() {
        let (system, spec, lato) = setup(14.0);
        let app = setup_app(nested_tree(), &system);
        let [first, _, _] = nested_leaves(&app.borrow());
        assert_fallback(
            &app,
            RetainedViewLabel {
                node: first,
                system: system.clone(),
                candidates: vec![lato, spec.font_id],
                direction: ParagraphDirection::Auto,
                scope: RootLabelScope::default(),
            },
        );
    }

    #[cfg(feature = "slug")]
    #[test]
    fn direction_scopes_shape_identical_mixed_labels_with_independent_base_levels() {
        use mikui_runtime::Direction;
        use mikui_text::shaping::Direction as Run;
        let (system, spec, lato) = setup(14.0);
        let app = setup_app(
            Mikui::new().child(
                View::new()
                    .class("p-4")
                    .direction(Direction::Rtl)
                    .child(Label::new(MIXED))
                    .child(
                        View::new()
                            .direction(Direction::Ltr)
                            .child(Label::new(MIXED)),
                    ),
            ),
            &system,
        );
        let mut app = app.borrow_mut();
        app.set_retained_view_labels(Some(multiple_request(&system, [lato, spec.font_id])));
        assert!(app.update_frame());
        let labels = app.shaped_view_labels();
        assert_eq!(labels.len(), 2);
        for ((_, shape), expected) in labels.iter().zip([Run::Rtl, Run::Ltr]) {
            assert_eq!(shape.layout().source(), MIXED);
            assert_eq!(shape.layout().plan().paragraphs()[0].direction, expected);
        }
        let origins: Vec<_> = app
            .scene()
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::PositionedText { origin, .. } => Some(origin.x),
                _ => None,
            })
            .collect();
        assert!(origins[0] > 256.0);
        assert_eq!(*origins.last().unwrap(), 16.0);
    }

    #[test]
    fn multiple_label_request_with_rich_sibling_uses_the_complete_ordinary_walk() {
        let (system, spec, lato) = setup(14.0);
        let app = setup_app(
            Mikui::new().child(
                View::new()
                    .class("p-4")
                    .child(Label::new(MIXED))
                    .child(View::new().child(Text::from_markup("<b>rich sibling</b>"))),
            ),
            &system,
        );
        let mut app = app.borrow_mut();
        assert!(app.update_frame());
        let ordinary = app.scene().clone();
        app.set_retained_view_labels(Some(multiple_request(&system, [lato, spec.font_id])));
        assert!(app.update_frame());
        assert!(app.shaped_view_labels().is_empty());
        assert_eq!(app.scene(), &ordinary);
    }
}

#[cfg(feature = "slug")]
mod shaped {
    use super::*;
    use mikui_graphics::slug_text::place_slug_run;
    use mikui_text::{GlyphFormat, LayoutGlyph, LayoutRun, TextLayout, TextRenderClass};
    use mikui_vector::{SlugBlobCache, SlugConfig};
    #[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
    use std::ops::Range;

    fn rows(oracle: &str) -> Vec<[i32; 6]> {
        oracle
            .lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| {
                l.split_whitespace()
                    .map(|v| v.parse().unwrap())
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap()
            })
            .collect()
    }
    // Raw pinned SFNT table metrics, independent of the provider/template.
    fn metrics(size: f32, leading: f32) -> (f32, f32, f32) {
        let u16be = |p| u16::from_be_bytes(FONT[p..p + 2].try_into().unwrap());
        let mut hhea = 0;
        let mut head = 0;
        for i in 0..usize::from(u16be(4)) {
            let p = 12 + i * 16;
            let offset = u32::from_be_bytes(FONT[p + 8..p + 12].try_into().unwrap()) as usize;
            match &FONT[p..p + 4] {
                b"hhea" => hhea = offset,
                b"head" => head = offset,
                _ => {}
            }
        }
        assert_ne!(hhea, 0);
        assert_eq!(u16be(head + 18), 1000);
        let scale = size / 1000.0;
        let a = i16::from_be_bytes(FONT[hhea + 4..hhea + 6].try_into().unwrap()) as f32 * scale;
        let d = -(i16::from_be_bytes(FONT[hhea + 6..hhea + 8].try_into().unwrap()) as f32) * scale;
        (a, d, a + (leading - a - d) / 2.0)
    }
    fn reference(source: &str, spec: &LayoutSpec, oracle: &str) -> Vec<LayoutRun> {
        let (a, d, baseline) = metrics(spec.font_size_px, spec.line_height_px);
        let scale = spec.font_size_px / 1000.0;
        let mut pen = 0;
        rows(oracle)
            .iter()
            .filter_map(|r| {
                let x = (pen + r[4]) as f32 * scale;
                pen += r[2];
                // HarfBuzz fixture glyph 1 is the verified, inkless U+0020.
                (r[0] != 1).then(|| LayoutRun {
                    font_id: spec.font_id,
                    render_class: TextRenderClass::Slug,
                    font_generation: 0,
                    font_size_px: spec.font_size_px,
                    variations: Default::default(),
                    synthesis_flags: 0,
                    hinting: Default::default(),
                    origin_x_px: x,
                    origin_y_px: 0.0,
                    line_y_baseline_px: baseline - r[5] as f32 * scale,
                    line_ascent_px: a,
                    line_descent_px: d,
                    glyphs: vec![LayoutGlyph {
                        glyph_id: r[0] as u32,
                        x_px: 0.0,
                        y_px: 0.0,
                        x_advance_px: r[2] as f32 * scale,
                        x_offset_px: 0.0,
                        y_offset_px: 0.0,
                        cluster: source[..r[1] as usize].chars().count() as u32,
                        subpixel_variant: 0,
                        format: GlyphFormat::Alpha,
                        fallback_char: None,
                    }],
                })
            })
            .collect()
    }
    /// The line of the text classes these tests use.
    fn paired_line(size: f32) -> f32 {
        match size {
            14.0 => 20.0,
            24.0 => 32.0,
            36.0 => 40.0,
            _ => panic!("no line for {size}"),
        }
    }
    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.001, "{a} != {b}");
    }
    #[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
    fn source_ranges(source: &str, oracle: &str) -> Vec<(Range<usize>, Range<usize>)> {
        let mut boundaries: Vec<_> = rows(oracle).iter().map(|row| row[1] as usize).collect();
        boundaries.sort_unstable();
        boundaries.dedup();
        boundaries.push(source.len());
        boundaries
            .windows(2)
            .map(|pair| {
                let [start, end] = [pair[0], pair[1]];
                (
                    start..end,
                    source[..start].chars().count()..source[..end].chars().count(),
                )
            })
            .collect()
    }

    fn geometry(layout: &TextLayout, source: &str, spec: &LayoutSpec, oracle: &str) {
        let expected = rows(oracle);
        let scale = spec.font_size_px / 1000.0;
        near(
            layout.logical_width_px,
            expected.iter().map(|r| r[2]).sum::<i32>() as f32 * scale,
        );
        assert_eq!(layout.lines.len(), 1);
        near(
            layout.lines[0].baseline_px,
            metrics(spec.font_size_px, spec.line_height_px).2,
        );
        let glyphs: Vec<_> = layout
            .runs
            .iter()
            .flat_map(|r| r.glyphs.iter().map(move |g| (r, g)))
            .collect();
        assert_eq!(glyphs.len(), expected.len());
        let mut pen = 0;
        for ((run, g), r) in glyphs.iter().zip(expected) {
            assert_eq!(run.font_id, spec.font_id);
            assert_eq!(g.glyph_id, r[0] as u32);
            assert_eq!(g.cluster, source[..r[1] as usize].chars().count() as u32);
            near(run.origin_x_px + g.x_px, pen as f32 * scale);
            near(g.x_advance_px, r[2] as f32 * scale);
            near(g.x_offset_px, r[4] as f32 * scale);
            near(g.y_offset_px, r[5] as f32 * scale);
            pen += r[2];
        }
    }
    fn retained(runs: &[LayoutRun], origin: Point) -> Scene {
        let mut scene = Scene::new(Size::new(512.0, 192.0));
        for run in runs {
            scene.push(Primitive::PositionedText {
                run: Arc::new(run.clone()),
                origin,
                color: Color::rgb(0.0, 0.0, 0.0),
            });
        }
        scene
    }
    // Independent fixture rows, placed with the retained contract's f32 order:
    // accumulate scaled advances, then add box origin, pen and offset. Folding
    // integer font-unit sums/offsets before scaling changes low bits at ordinary
    // sizes and can cross an RGBA quantization boundary on Lavapipe. Keep the
    // reference glyphs zero-offset and absolute, avoiding a second reassociation
    // through their per-glyph run origins. No bridge output supplies positions.
    pub(super) fn reference_at_origin(
        source: &str,
        spec: &LayoutSpec,
        oracle: &str,
        origin: Point,
        color: Color,
    ) -> Scene {
        let mut runs = reference(source, spec, oracle);
        let mut visible = runs.iter_mut();
        let scale = spec.font_size_px / 1000.0;
        let baseline = metrics(spec.font_size_px, spec.line_height_px).2;
        let mut pen = 0.0;
        for r in rows(oracle) {
            let x = origin.x + pen + r[4] as f32 * scale;
            let y = origin.y + baseline - r[5] as f32 * scale;
            pen += r[2] as f32 * scale;
            if r[0] != 1 {
                let run = visible.next().unwrap();
                run.origin_x_px = x;
                run.line_y_baseline_px = y;
            }
        }
        let mut scene = retained(&runs, Point::new(0.0, 0.0));
        for primitive in &mut scene.primitives {
            if let Primitive::PositionedText { color: c, .. } = primitive {
                *c = color;
            }
        }
        scene
    }
    fn direct(scene: &Scene, system: &dyn TextSystem) -> Scene {
        let mut out = Scene::new(scene.viewport);
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        for p in &scene.primitives {
            let Primitive::PositionedText { run, origin, color } = p else {
                panic!("retained run expected");
            };
            let result = place_slug_run(
                system,
                &mut cache,
                run,
                1.0,
                1.0,
                [origin.x, origin.y],
                *color,
            );
            assert!(
                result.bitmap_fallback.is_empty(),
                "no per-scalar repair may reconstruct shaped clusters"
            );
            for g in result.glyphs {
                out.push(Primitive::SlugGlyph(g));
            }
        }
        out
    }
    fn origins(scene: &Scene) -> Vec<[f32; 2]> {
        scene
            .primitives
            .iter()
            .map(|p| match p {
                Primitive::SlugGlyph(g) => g.origin_px,
                _ => panic!("glyph expected"),
            })
            .collect()
    }
    #[test]
    fn measure_and_actual_slug_placement_match_independent_oracle() {
        for size in [11.0, 23.0, 47.5] {
            let (system, spec, lato) = setup(size);
            for &(source, oracle) in CASES {
                let bridge = prepare_bidi_text(
                    system.clone(),
                    source,
                    &spec,
                    None,
                    None,
                    &[lato, spec.font_id],
                    ParagraphDirection::Auto,
                )
                .unwrap();
                geometry(bridge.layout().measured(), source, &spec, oracle);
                let origin = Point::new(16.0, 40.0);
                let scene = bridge
                    .scene(origin, Size::new(512.0, 192.0), Color::rgb(0.0, 0.0, 0.0))
                    .unwrap();
                let actual = origins(&direct(&scene, bridge.system()));
                let expected = origins(&direct(
                    &retained(&reference(source, &spec, oracle), origin),
                    bridge.system(),
                ));
                assert_eq!(actual.len(), expected.len());
                for (a, e) in actual.iter().zip(expected) {
                    near(a[0], e[0]);
                    near(a[1], e[1]);
                }
                // Scene glyphs preserve their measured identity and logical map.
                let painted: Vec<_> = scene
                    .primitives
                    .iter()
                    .flat_map(|p| match p {
                        Primitive::PositionedText { run, .. } => run.glyphs.iter(),
                        _ => panic!("run expected"),
                    })
                    .collect();
                let measured: Vec<_> = bridge
                    .layout()
                    .measured()
                    .runs
                    .iter()
                    .flat_map(|r| &r.glyphs)
                    .filter(|g| g.glyph_id != 1)
                    .collect();
                assert_eq!(painted, measured);
            }
        }
    }
    #[test]
    fn normal_label_entry_shares_measured_runs_and_accessible_source_identity() {
        use mikui_core::components::{Label, Mikui, Text};
        use mikui_graphics::retained_label::{walk_root_label, RootLabelScope};
        for class in ["p-4", "p-4 text-2xl", "p-4 text-4xl"] {
            let size = if class.ends_with("2xl") {
                24.0
            } else if class.ends_with("4xl") {
                36.0
            } else {
                14.0
            };
            let (system, mut spec, lato) = setup(size);
            let options = label_options(&*system);
            spec.line_height_px = paired_line(size);
            for &(source, oracle) in CASES {
                for app in [
                    Mikui::new().child(Label::new(source).for_id("source-control").class(class)),
                    Mikui::new().child(
                        Text::new(source)
                            .variant(mikui_runtime::TextVariant::Label)
                            .class(class),
                    ),
                ] {
                    let tree = app.tree();
                    let node = tree.get(tree.root()).unwrap().children[0];
                    let result = walk_root_label(
                        tree,
                        &mikui_graphics::WgpuRendererRegistry::with_defaults(),
                        &options,
                        system.clone(),
                        &[lato, spec.font_id],
                        ParagraphDirection::Auto,
                        RootLabelScope::default(),
                    )
                    .unwrap();
                    let shaped = result
                        .shaped
                        .as_ref()
                        .expect("ordinary Label/Text must enter shaping");
                    let measured = shaped.layout().measured();
                    geometry(measured, source, &spec, oracle);
                    let painted: Vec<_> = result
                        .walk
                        .scene
                        .primitives
                        .iter()
                        .flat_map(|p| match p {
                            Primitive::PositionedText { run, .. } => run.glyphs.iter(),
                            _ => panic!("isolated plain root run"),
                        })
                        .collect();
                    assert_eq!(
                        painted,
                        measured
                            .runs
                            .iter()
                            .flat_map(|r| &r.glyphs)
                            .filter(|g| g.glyph_id != 1)
                            .collect::<Vec<_>>()
                    );
                    let rect = result.snapshot.layout.get(node).unwrap();
                    near(rect.origin.x, 0.0);
                    near(rect.origin.y, 0.0);
                    near(
                        rect.size.width,
                        options.viewport.width + mikui_layout::WIDTH_RECOVERY_EPSILON_PX,
                    );
                    near(rect.size.height, measured.block_height_px + 32.0);
                    let Primitive::PositionedText { origin, color, .. } =
                        result.walk.scene.primitives[0]
                    else {
                        panic!("root run")
                    };
                    assert_eq!(origin, Point::new(16.0, 16.0));
                    assert_eq!(
                        origins(&direct(&result.walk.scene, &*system)),
                        origins(&direct(
                            &reference_at_origin(source, &spec, oracle, origin, color),
                            &*system
                        )),
                        "exact f32 origins from independent fixture rows"
                    );
                    assert_eq!(
                        result.walk.scene,
                        shaped.scene(origin, options.viewport, color).unwrap()
                    );
                    let access =
                        mikui_a11y::compute_accessibility_tree(tree, &result.snapshot.layout);
                    let accessible = access.get(node).unwrap();
                    assert_eq!(accessible.name.as_deref(), Some(source));
                    assert_eq!(accessible.id, node);
                    assert_eq!(accessible.bounds, rect);
                    assert!(!accessible.focusable);
                    assert_eq!(shaped.layout().source(), source);
                    let ordinary = mikui_graphics::walk_app_tree(
                        tree,
                        &mikui_graphics::WgpuRendererRegistry::with_defaults(),
                        &options,
                    )
                    .unwrap();
                    assert!(ordinary
                        .scene
                        .primitives
                        .iter()
                        .all(|p| matches!(p, Primitive::Text(_))));
                }
            }
        }
    }

    #[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
    #[test]
    fn host_view_shapes_only_the_selected_label_in_the_committed_frame() {
        use mikui_graphics::WgpuApp;
        let (system, mut spec, lato) = setup(14.0);
        spec.line_height_px = paired_line(14.0);
        let app = view_host::setup_app(view_host::tree(), &system);
        let (_, baseline) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let baseline = baseline.unwrap();
        let ordinary = app.borrow().scene().clone();
        let children = view_host::children(&app.borrow());
        let request = view_host::request(&app.borrow(), &system, [lato, spec.font_id]);
        let (_, snapshot) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || {
                app.borrow_mut()
                    .set_retained_view_label(Some(request.clone()));
            },
        );
        let snapshot = snapshot.unwrap();
        {
            let app = app.borrow();
            let (node, shaped) = app.shaped_view_label().expect("selected label shaped");
            assert_eq!(node, children[1]);
            assert_eq!(shaped.layout().source(), MIXED);
            let measured = shaped.layout().measured();
            geometry(measured, MIXED, &spec, CASES[0].1);
            assert_eq!(
                shaped.layout().source_ranges(),
                source_ranges(MIXED, CASES[0].1)
            );

            let core = app.core().unwrap().borrow();
            let accessibility =
                mikui_a11y::compute_accessibility_tree(core.tree(), &snapshot.layout);
            let rect = snapshot.layout.get(node).unwrap();
            near(rect.size.height, measured.block_height_px + 32.0);
            let accessible = accessibility.get(node).unwrap();
            assert_eq!(accessible.name.as_deref(), Some(MIXED));
            assert_eq!(accessible.bounds, rect);
            assert!(!accessible.focusable);
            assert_eq!(
                snapshot.layout.get(children[0]),
                baseline.layout.get(children[0])
            );
            assert_eq!(app.scene().primitives[0], ordinary.primitives[0]);
            let Primitive::PositionedText { origin, color, .. } = app.scene().primitives[1] else {
                panic!("nested positioned run");
            };
            assert_eq!(
                origin,
                Point::new(rect.origin.x + 16.0, rect.origin.y + 16.0)
            );
            let mut selected = app.scene().clone();
            selected.primitives.remove(0);
            assert_eq!(
                selected,
                shaped.scene(origin, app.scene().viewport, color).unwrap()
            );
            assert_eq!(
                origins(&direct(&selected, &*system)),
                origins(&direct(
                    &reference_at_origin(MIXED, &spec, CASES[0].1, origin, color),
                    &*system
                ))
            );
        }
        let mut app = app.borrow_mut();
        assert!(!app.update_frame(), "clean frame keeps the same projection");
        app.set_surface_size(1024, 384, 2.0);
        assert!(app.update_frame());
        assert!(app.shaped_view_label().is_none());
        assert_eq!(app.scene(), &ordinary);
        app.set_surface_size(512, 192, 1.0);
        assert!(app.update_frame());
        assert!(app.shaped_view_label().is_some());
        let (other, _, _) = setup(14.0);
        app.set_text_system(other);
        assert!(app.update_frame());
        assert!(app.shaped_view_label().is_none());
        app.set_text_system(system);
        assert!(app.update_frame());
        assert!(app.shaped_view_label().is_some());
        app.set_retained_view_label(None);
        assert!(app.update_frame());
        assert!(app.shaped_view_label().is_none());
        assert_eq!(app.scene(), &ordinary);
    }

    #[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
    #[test]
    fn host_view_commits_independent_shapes_and_refreshes_them_after_mutation() {
        check_host_view_shapes(false);
    }

    #[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
    #[test]
    fn nested_view_commits_independent_shapes_and_refreshes_them_after_mutation() {
        check_host_view_shapes(true);
    }

    #[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
    fn check_host_view_shapes(nested: bool) {
        use mikui_graphics::WgpuApp;
        use mikui_text::shaping::Direction;

        let (system, spec, lato) = setup(14.0);
        let (app, [first, middle, last]) = if nested {
            let app = view_host::setup_app(view_host::nested_tree(), &system);
            let leaves = view_host::nested_leaves(&app.borrow());
            (app, leaves)
        } else {
            let app = view_host::setup_app(view_host::multiple_tree(), &system);
            let leaves = view_host::children(&app.borrow()).try_into().unwrap();
            (app, leaves)
        };
        let (_, baseline) = WgpuApp::update_owner_frame(&app, || {}, || {});
        let ordinary = app.borrow().scene().clone();
        let request = view_host::multiple_request(&system, [lato, spec.font_id]);
        let (_, snapshot) = WgpuApp::update_owner_frame(
            &app,
            || {},
            || app.borrow_mut().set_retained_view_labels(Some(request)),
        );
        let snapshot = snapshot.unwrap();
        let mut app = app.borrow_mut();
        {
            let [(first_id, first_shape), (last_id, last_shape)] = app.shaped_view_labels() else {
                panic!("two independently shaped labels");
            };
            assert_eq!((*first_id, *last_id), (first, last));
            let mut painted = app.scene().primitives.as_slice();
            let core = app.core().unwrap().borrow();
            let accessibility =
                mikui_a11y::compute_accessibility_tree(core.tree(), &snapshot.layout);
            for ((node, shape), ((source, oracle), (size, leading, padding))) in app
                .shaped_view_labels()
                .iter()
                .zip(CASES.iter().zip([(14.0, 20.0, 8.0), (20.0, 20.0, 0.0)]))
            {
                let layout = shape.layout();
                assert_eq!(layout.source(), *source);
                assert_eq!(layout.source_ranges(), source_ranges(source, oracle));
                let [paragraph] = layout.plan().paragraphs() else {
                    panic!("one paragraph");
                };
                assert_eq!(
                    paragraph.direction,
                    if *node == first {
                        Direction::Ltr
                    } else {
                        Direction::Rtl
                    }
                );
                let spec = LayoutSpec {
                    font_id: spec.font_id,
                    font_size_px: size,
                    line_height_px: leading,
                    ..Default::default()
                };
                geometry(layout.measured(), source, &spec, oracle);
                let rect = snapshot.layout.get(*node).unwrap();
                near(rect.size.height, layout.measured().block_height_px);
                let label = accessibility.get(*node).unwrap();
                assert_eq!(label.name.as_deref(), Some(*source));
                assert_eq!(label.bounds, rect);

                let Primitive::PositionedText { origin, color, .. } = painted[0] else {
                    panic!("shaped label paint");
                };
                assert_eq!(origin, Point::new(rect.origin.x + padding, rect.origin.y));
                let expected = shape.scene(origin, app.scene().viewport, color).unwrap();
                let (span, rest) = painted.split_at(expected.primitives.len());
                assert_eq!(span, expected.primitives);
                for (bytes, scalars) in layout.source_ranges() {
                    if &source[bytes.clone()] == " " {
                        let space = scalars.start as u32;
                        assert!(layout
                            .measured()
                            .runs
                            .iter()
                            .flat_map(|run| &run.glyphs)
                            .any(|glyph| glyph.cluster == space && glyph.x_advance_px > 0.0));
                        assert!(span.iter().all(|primitive| {
                            matches!(primitive, Primitive::PositionedText { run, .. }
                                if run.glyphs.iter().all(|glyph| glyph.cluster != space))
                        }));
                    }
                }
                painted = rest;
                if *node == first {
                    assert_eq!(painted[0], ordinary.primitives[1]);
                    painted = &painted[1..];
                }
            }
            assert!(painted.is_empty());
            assert_eq!(
                snapshot.layout.get(middle),
                baseline.unwrap().layout.get(middle)
            );
            assert_ne!(
                first_shape.layout().source_ranges(),
                last_shape.layout().source_ranges()
            );
        }
        assert!(!app.update_frame());
        let core = app.core().unwrap().clone();
        {
            let mut core = core.borrow_mut();
            assert!(core.tree_mut().set_text(first, "aאבz"));
            assert!(core.tree_mut().set_text(middle, MIXED));
            assert!(core.tree_mut().remove_node(last).is_some());
        }
        assert!(app.update_frame());
        let (node, shape) = app
            .shaped_view_label()
            .expect("only the changed sibling shaped");
        assert_eq!(node, middle);
        assert_eq!(shape.layout().source(), MIXED);
        assert_eq!(
            shape.layout().source_ranges(),
            source_ranges(MIXED, CASES[0].1)
        );
        assert!(matches!(
            app.scene().primitives.first(),
            Some(Primitive::Text(text)) if text.content == "aאבz"
        ));
        assert!(core.borrow_mut().tree_mut().set_text(first, "office"));
        assert!(app.update_frame());
        let [(first_id, first_shape), (middle_id, middle_shape)] = app.shaped_view_labels() else {
            panic!("two labels using independent faces");
        };
        assert_eq!((*first_id, *middle_id), (first, middle));
        assert_eq!(first_shape.layout().measured().runs[0].font_id, lato);
        assert_eq!(
            middle_shape.layout().measured().runs[0].font_id,
            spec.font_id
        );
        app.set_retained_view_label(Some(mikui_graphics::retained_label::RetainedViewLabel {
            node: middle,
            system: system.clone(),
            candidates: vec![lato, spec.font_id],
            direction: ParagraphDirection::Auto,
            scope: Default::default(),
        }));
        assert!(app.update_frame());
        assert_eq!(app.shaped_view_label().unwrap().0, middle);
        assert!(matches!(
            app.scene().primitives.first(),
            Some(Primitive::Text(_))
        ));

        app.set_retained_view_labels(None);
        assert!(app.update_frame());
        assert!(app.shaped_view_labels().is_empty());
        assert!(app
            .scene()
            .primitives
            .iter()
            .all(|p| matches!(p, Primitive::Text(_))));
    }

    #[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
    #[test]
    fn host_view_falls_back_per_label_at_final_width_and_ink_bounds() {
        let (system, spec, lato) = setup(14.0);
        let app = view_host::setup_app(view_host::multiple_tree(), &system);
        let [first, _, last] = view_host::children(&app.borrow()).try_into().unwrap();
        let mut app = app.borrow_mut();
        let core = app.core().unwrap().clone();
        let long = format!("{MIXED} {MIXED} {MIXED}");
        assert!(core.borrow_mut().tree_mut().set_text(first, &long));
        app.set_surface_size(145, 192, 1.0);
        assert!(app.update_frame());
        let ordinary = app.scene().clone();
        app.set_retained_view_labels(Some(view_host::multiple_request(
            &system,
            [lato, spec.font_id],
        )));
        assert!(app.update_frame());
        assert_eq!(app.shaped_view_label().unwrap().0, last);
        assert_eq!(app.scene().primitives[..2], ordinary.primitives[..2]);
        let Primitive::Text(ordinary_last) = &ordinary.primitives[2] else {
            panic!("ordinary last label");
        };
        assert!(matches!(
            app.scene().primitives[2],
            Primitive::PositionedText { origin, .. } if origin == ordinary_last.rect.origin
        ));

        assert!(core.borrow_mut().tree_mut().set_text(first, MIXED));
        app.set_surface_size(512, 64, 1.0);
        assert!(app.update_frame());
        assert_eq!(app.shaped_view_label().unwrap().0, first);
        assert!(matches!(
            app.scene().primitives.last(),
            Some(Primitive::Text(text)) if text.content == MIRRORED
        ));
    }

    #[cfg(all(feature = "gpu-tests", feature = "winit", not(target_arch = "wasm32")))]
    #[test]
    fn host_view_gpu_readback_matches_independent_positions_and_ordinary_sibling() {
        let (system, mut spec, lato) = setup(14.0);
        spec.line_height_px = paired_line(14.0);
        let app = view_host::setup_app(view_host::tree(), &system);
        let request = view_host::request(&app.borrow(), &system, [lato, spec.font_id]);
        let mut app = app.borrow_mut();
        assert!(app.update_frame());
        let ordinary = app.scene().clone();
        app.set_retained_view_label(Some(request));
        assert!(app.update_frame());
        let Primitive::PositionedText { origin, color, .. } = app.scene().primitives[1] else {
            panic!("nested positioned run");
        };
        let mut reference = reference_at_origin(MIXED, &spec, CASES[0].1, origin, color);
        reference
            .primitives
            .insert(0, ordinary.primitives[0].clone());
        let (host, mut renderer) = super::gpu::host();
        let expected = super::gpu::draw(&host, &mut renderer, &reference, &*system);
        let actual = super::gpu::draw(&host, &mut renderer, app.scene(), &*system);
        super::shaped_frame::assert_same_frame(&expected, &actual);
        let fallback = super::gpu::draw(&host, &mut renderer, &ordinary, &*system);
        let Primitive::Text(sibling) = &ordinary.primitives[0] else {
            panic!("ordinary sibling");
        };
        let sibling_rows = (sibling.rect.origin.y + sibling.rect.size.height) as usize * 512 * 4;
        assert!(actual[..sibling_rows]
            .chunks_exact(4)
            .any(|pixel| pixel[0] < 240));
        super::shaped_frame::assert_same_frame(&actual[..sibling_rows], &fallback[..sibling_rows]);
        assert!(actual[sibling_rows..] != fallback[sibling_rows..]);
    }

    #[test]
    fn normal_body_text_preserves_latin_ligatures_and_invisible_source_controls() {
        use mikui_core::components::{Mikui, Text};
        use mikui_graphics::retained_label::{walk_root_label, RootLabelScope};
        let (system, spec, lato) = setup(16.0);
        for source in ["éffi", "a\u{2067}ب\u{2069} z"] {
            let app = Mikui::new()
                .child(Text::new(source).class("px-4 py-8 leading-none text-muted-foreground"));
            let options = label_options(&*system);
            let result = walk_root_label(
                app.tree(),
                &mikui_graphics::WgpuRendererRegistry::with_defaults(),
                &options,
                system.clone(),
                &[lato, spec.font_id],
                ParagraphDirection::Auto,
                RootLabelScope::default(),
            )
            .unwrap();
            let shaped = result
                .shaped
                .as_ref()
                .expect("ordinary body Text must enter shaping");
            let measured = shaped.layout().measured();
            assert_eq!(measured.line_height_px, 16.0);
            assert!(measured.runs.iter().all(|r| r.font_size_px == 16.0));
            assert_eq!(shaped.layout().source(), source);
            let ranges = shaped.layout().source_ranges();
            assert_eq!(ranges.first().unwrap().0.start, 0);
            assert_eq!(ranges.last().unwrap().0.end, source.len());
            assert_eq!(ranges.last().unwrap().1.end, source.chars().count());
            assert!(ranges
                .windows(2)
                .all(|r| r[0].0.end == r[1].0.start && r[0].1.end == r[1].1.start));
            if source == "éffi" {
                assert!(ranges
                    .iter()
                    .any(|(bytes, scalars)| &source[bytes.clone()] == "ffi" && scalars.len() == 3));
            } else {
                for control in ['\u{2067}', '\u{2069}'] {
                    let (byte, _) = source.char_indices().find(|(_, c)| *c == control).unwrap();
                    let scalar = source[..byte].chars().count() as u32;
                    assert!(measured
                        .runs
                        .iter()
                        .flat_map(|r| &r.glyphs)
                        .all(|g| g.cluster != scalar));
                }
            }
            let node = app.tree().get(app.tree().root()).unwrap().children[0];
            let access =
                mikui_a11y::compute_accessibility_tree(app.tree(), &result.snapshot.layout);
            assert_eq!(access.get(node).unwrap().name.as_deref(), Some(source));
            let Primitive::PositionedText { origin, color, .. } = result.walk.scene.primitives[0]
            else {
                panic!("root run")
            };
            assert_eq!(origin, Point::new(16.0, 32.0));
            assert_eq!(
                result.walk.scene,
                shaped.scene(origin, options.viewport, color).unwrap()
            );
        }
    }

    #[test]
    fn normal_label_cannot_use_legacy_width_recovery_slack_to_avoid_fallback() {
        use mikui_core::components::{Label, Mikui};
        use mikui_graphics::retained_label::RootLabelScope;
        let (system, mut spec, _) = setup(14.0);
        spec.line_height_px = paired_line(14.0);
        let bridge = prepare_bidi_text(
            system.clone(),
            MIXED,
            &spec,
            None,
            None,
            &[spec.font_id],
            ParagraphDirection::Auto,
        )
        .unwrap();
        let app = Mikui::new().child(Label::new(MIXED).class("p-4"));
        let options = mikui_graphics::WalkOptions {
            viewport: Size::new(
                bridge.layout().measured().logical_width_px + 32.0
                    - mikui_layout::WIDTH_RECOVERY_EPSILON_PX / 2.0,
                192.0,
            ),
            ..label_options(&*system)
        };
        assert_label_fallback(
            app.tree(),
            &options,
            system.clone(),
            &[spec.font_id],
            RootLabelScope::default(),
        );
    }

    #[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
    #[test]
    fn actual_normal_label_root_readbacks_and_negative_offsets() {
        use mikui_core::components::{Label, Mikui};
        use mikui_graphics::retained_label::{walk_root_label, RootLabelScope};
        let (host, mut renderer) = super::gpu::host();
        for (class, size) in [
            ("p-4", 14.0),
            ("p-4 text-2xl", 24.0),
            ("p-4 text-4xl", 36.0),
        ] {
            let (system, mut spec, lato) = setup(size);
            let options = label_options(&*system);
            spec.line_height_px = paired_line(size);
            for &(source, oracle) in CASES {
                let app = Mikui::new().child(Label::new(source).class(class));
                let result = walk_root_label(
                    app.tree(),
                    &mikui_graphics::WgpuRendererRegistry::with_defaults(),
                    &options,
                    system.clone(),
                    &[lato, spec.font_id],
                    ParagraphDirection::Auto,
                    RootLabelScope::default(),
                )
                .unwrap();
                assert!(result.shaped.is_some());
                let Primitive::PositionedText { origin, color, .. } =
                    result.walk.scene.primitives[0]
                else {
                    panic!("root run")
                };
                let reference = reference_at_origin(source, &spec, oracle, origin, color);
                let expected = super::gpu::draw(&host, &mut renderer, &reference, &*system);
                assert!(expected.iter().step_by(4).filter(|&&c| c < 240).count() > 30);
                super::shaped_frame::assert_same_frame(
                    &expected,
                    &super::gpu::draw(&host, &mut renderer, &result.walk.scene, &*system),
                );
                if source == MIXED {
                    for factor in [0.0, -1.0, 2.0] {
                        let mut wrong = result.walk.scene.clone();
                        for p in &mut wrong.primitives {
                            if let Primitive::PositionedText { run, .. } = p {
                                for g in &mut Arc::make_mut(run).glyphs {
                                    g.x_offset_px *= factor;
                                    g.y_offset_px *= factor;
                                }
                            }
                        }
                        assert_ne!(
                            expected,
                            super::gpu::draw(&host, &mut renderer, &wrong, &*system)
                        );
                    }
                }
            }
        }
    }
    #[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
    #[test]
    fn actual_mixed_retained_and_direct_readbacks() {
        let (host, mut renderer) = super::gpu::host();
        let origin = Point::new(16.0, 40.0);
        // Exact binary font scales keep byte-exact pixel parity independent of
        // accumulation roundoff: 1000-unit Amiri at 1/32 and 1/16.
        for size in [31.25, 62.5] {
            let (system, spec, lato) = setup(size);
            for &(source, oracle) in CASES {
                let bridge = prepare_bidi_text(
                    system.clone(),
                    source,
                    &spec,
                    None,
                    None,
                    &[lato, spec.font_id],
                    ParagraphDirection::Auto,
                )
                .unwrap();
                geometry(bridge.layout().measured(), source, &spec, oracle);
                let expected = super::gpu::draw(
                    &host,
                    &mut renderer,
                    &retained(&reference(source, &spec, oracle), origin),
                    &*system,
                );
                assert!(expected.iter().step_by(4).filter(|&&c| c < 240).count() > 70);
                let scene = bridge
                    .scene(origin, Size::new(512.0, 192.0), Color::rgb(0.0, 0.0, 0.0))
                    .unwrap();
                for actual in [&scene, &direct(&scene, bridge.system())] {
                    super::shaped_frame::assert_same_frame(
                        &expected,
                        &super::gpu::draw(&host, &mut renderer, actual, bridge.system()),
                    );
                }
                if source == MIXED {
                    for factor in [0.0, -1.0, 2.0] {
                        let mut wrong = scene.clone();
                        for p in &mut wrong.primitives {
                            if let Primitive::PositionedText { run, .. } = p {
                                for g in &mut Arc::make_mut(run).glyphs {
                                    g.x_offset_px *= factor;
                                    g.y_offset_px *= factor;
                                }
                            }
                        }
                        for actual in [&wrong, &direct(&wrong, bridge.system())] {
                            assert_ne!(
                                expected,
                                super::gpu::draw(&host, &mut renderer, actual, bridge.system()),
                                "offset factor {factor}"
                            );
                        }
                    }
                }
                let mut wrong = scene.clone();
                for p in &mut wrong.primitives {
                    if let Primitive::PositionedText { run, .. } = p {
                        let run = Arc::make_mut(run);
                        let last = run.glyphs.last().unwrap().x_px;
                        for g in &mut run.glyphs {
                            g.x_px = last - g.x_px;
                        }
                    }
                }
                assert_ne!(
                    expected,
                    super::gpu::draw(&host, &mut renderer, &wrong, bridge.system()),
                    "visual order must matter"
                );
                assert_ne!(
                    expected,
                    super::gpu::draw(
                        &host,
                        &mut renderer,
                        &retained(&system.layout(source, &spec, None), origin),
                        &*system
                    )
                );
            }
        }
    }
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
#[path = "common/shaped_frame.rs"]
mod shaped_frame;

#[cfg(all(
    not(target_arch = "wasm32"),
    any(all(feature = "slug", feature = "winit"), feature = "gpu-tests")
))]
mod gpu {
    use super::*;
    #[cfg(feature = "gpu-tests")]
    use mikui_graphics::render::{
        embedded::{EmbeddedColorSpace, EmbeddedRenderer},
        offscreen::OffscreenRenderer,
    };
    #[cfg(feature = "gpu-tests")]
    pub fn host() -> (OffscreenRenderer, EmbeddedRenderer) {
        #[cfg(target_os = "macos")]
        let backend = wgpu::Backends::METAL;
        #[cfg(not(target_os = "macos"))]
        let backend = wgpu::Backends::VULKAN;
        let host =
            OffscreenRenderer::with_backends(backend, 512, 192).expect("real adapter required");
        #[cfg(target_os = "macos")]
        assert_eq!(host.adapter_info().backend, wgpu::Backend::Metal);
        #[cfg(not(target_os = "macos"))]
        {
            assert_eq!(host.adapter_info().backend, wgpu::Backend::Vulkan);
            assert_eq!(host.adapter_info().device_type, wgpu::DeviceType::Cpu);
        }
        eprintln!("Bidi bridge adapter: {:?}", host.adapter_info());
        let renderer = EmbeddedRenderer::new(
            host.device(),
            host.format(),
            EmbeddedColorSpace::EncodedUnorm,
        );
        (host, renderer)
    }
    #[cfg(feature = "gpu-tests")]
    pub fn draw(
        host: &OffscreenRenderer,
        renderer: &mut EmbeddedRenderer,
        scene: &Scene,
        system: &dyn TextSystem,
    ) -> Vec<u8> {
        host.clear(wgpu::Color::WHITE);
        let mut encoder = host.device().create_command_encoder(&Default::default());
        renderer.render_into(
            host.device(),
            host.queue(),
            &mut encoder,
            host.view(),
            (512, 192),
            scene,
            system,
        );
        host.queue().submit([encoder.finish()]);
        host.read_rgba().unwrap()
    }

    #[cfg(all(feature = "gpu-tests", feature = "winit"))]
    #[test]
    fn nested_host_labels_match_the_offscreen_reference() {
        let (system, spec, lato) = setup(14.0);
        let app = view_host::setup_app(view_host::nested_tree(), &system);
        let mut app = app.borrow_mut();
        assert!(app.update_frame());
        let ordinary = app.scene().clone();
        app.set_retained_view_labels(Some(view_host::multiple_request(
            &system,
            [lato, spec.font_id],
        )));
        assert!(app.update_frame());
        #[cfg(feature = "slug")]
        let reference = {
            assert_eq!(app.shaped_view_labels().len(), 2);
            let [Primitive::Text(first), sibling, Primitive::Text(last)] =
                ordinary.primitives.as_slice()
            else {
                panic!("three ordinary labels");
            };
            let mut reference = Scene::new(ordinary.viewport);
            for (index, (text, (source, oracle))) in
                [first, last].into_iter().zip(CASES).enumerate()
            {
                if index == 1 {
                    reference.push(sibling.clone());
                }
                let spec = LayoutSpec {
                    font_id: spec.font_id,
                    font_size_px: text.style.font_size_px,
                    line_height_px: text.style.line_height_px,
                    ..Default::default()
                };
                reference.primitives.extend(
                    super::shaped::reference_at_origin(
                        source,
                        &spec,
                        oracle,
                        text.rect.origin,
                        text.style.color,
                    )
                    .primitives,
                );
            }
            reference
        };
        #[cfg(not(feature = "slug"))]
        let reference = {
            assert!(app.shaped_view_labels().is_empty());
            assert_eq!(app.scene(), &ordinary);
            ordinary
        };
        let (host, mut renderer) = host();
        let expected = draw(&host, &mut renderer, &reference, &*system);
        let actual = draw(&host, &mut renderer, app.scene(), &*system);
        assert!(actual.chunks_exact(4).any(|pixel| pixel[0] < 240));
        super::shaped_frame::assert_same_frame(&expected, &actual);
        #[cfg(feature = "slug")]
        assert_ne!(actual, draw(&host, &mut renderer, &ordinary, &*system));
    }

    #[cfg(feature = "winit")]
    #[test]
    fn wrapped_fallback_moves_the_next_label_out_of_the_guarded_viewport() {
        let (system, spec, lato) = setup(14.0);
        let app = view_host::setup_app(view_host::nested_tree(), &system);
        let [first, middle, last] = view_host::nested_leaves(&app.borrow());
        let mut app = app.borrow_mut();
        app.set_retained_view_labels(Some(view_host::multiple_request(
            &system,
            [lato, spec.font_id],
        )));
        assert!(app.update_frame());
        #[cfg(feature = "slug")]
        assert_eq!(app.shaped_view_labels().last().unwrap().0, last);

        let core = app.core().unwrap().clone();
        assert!(core
            .borrow_mut()
            .tree_mut()
            .set_text(middle, &"office ".repeat(150)));
        assert!(app.update_frame());
        let actual_scene = app.scene().clone();
        #[cfg(feature = "slug")]
        assert!(matches!(app.shaped_view_labels(), [(id, _)] if *id == first));
        #[cfg(not(feature = "slug"))]
        {
            let _ = (first, last);
            assert!(app.shaped_view_labels().is_empty());
        }

        app.set_retained_view_labels(None);
        assert!(app.update_frame());
        let ordinary = app.scene();
        let [Primitive::Text(first), Primitive::Text(middle), Primitive::Text(last)] =
            ordinary.primitives.as_slice()
        else {
            panic!("three ordinary labels");
        };
        assert!(middle.rect.size.height > ordinary.viewport.height);
        assert!(last.rect.origin.y > ordinary.viewport.height);
        assert_eq!(
            &actual_scene.primitives[actual_scene.primitives.len() - 2..],
            &ordinary.primitives[1..],
        );

        assert!(first.rect.origin.y < middle.rect.origin.y);
        #[cfg(not(feature = "slug"))]
        assert_eq!(&actual_scene, ordinary);

        #[cfg(feature = "gpu-tests")]
        {
            #[cfg(feature = "slug")]
            let reference = {
                let spec = LayoutSpec {
                    font_id: spec.font_id,
                    font_size_px: first.style.font_size_px,
                    line_height_px: first.style.line_height_px,
                    ..Default::default()
                };
                let (source, oracle) = CASES[0];
                let mut reference = super::shaped::reference_at_origin(
                    source,
                    &spec,
                    oracle,
                    first.rect.origin,
                    first.style.color,
                );
                reference
                    .primitives
                    .extend_from_slice(&ordinary.primitives[1..]);
                reference
            };
            #[cfg(not(feature = "slug"))]
            let reference = ordinary.clone();
            let (host, mut renderer) = host();
            let expected = draw(&host, &mut renderer, &reference, &*system);
            let actual = draw(&host, &mut renderer, &actual_scene, &*system);
            assert!(actual.chunks_exact(4).any(|pixel| pixel[0] < 240));
            super::shaped_frame::assert_same_frame(&expected, &actual);
        }
    }

    #[cfg(feature = "gpu-tests")]
    #[test]
    fn explicit_whole_source_bitmap_degradation_remains_visible_in_both_lanes() {
        let (host, mut renderer) = host();
        let (system, spec, _) = setup(23.0);
        let source = "aאבz bitmap fi"; // unsupported input remains intact for caller degradation
        assert!(prepare_bidi_text(
            system.clone(),
            source,
            &spec,
            None,
            None,
            &[spec.font_id],
            ParagraphDirection::Auto
        )
        .is_err());
        let runs = system.layout(source, &LayoutSpec::default(), None);
        assert_eq!(
            runs.iter().map(|r| r.glyphs.len()).sum::<usize>(),
            source.chars().count()
        );
        let mut scene = Scene::new(Size::new(512.0, 192.0));
        for run in runs {
            assert_eq!(run.font_id, mikui_text::FontId::BITMAP);
            scene.push(Primitive::PositionedText {
                run: Arc::new(run),
                origin: Point::new(16.0, 40.0),
                color: Color::rgb(0.0, 0.0, 0.0),
            });
        }
        let pixels = draw(&host, &mut renderer, &scene, &*system);
        assert!(pixels.iter().step_by(4).filter(|&&c| c < 240).count() > 40);

        // The ordinary-label entry must also paint the complete original
        // source through the normal widget path when shaping refuses it.
        use mikui_core::components::{Label, Mikui};
        use mikui_graphics::retained_label::{walk_root_label, RootLabelScope};
        let app = Mikui::new().child(Label::new(source).class("p-4"));
        let registry = mikui_graphics::WgpuRendererRegistry::with_defaults();
        let options = label_options(&*system);
        let result = walk_root_label(
            app.tree(),
            &registry,
            &options,
            system.clone(),
            &[spec.font_id],
            ParagraphDirection::Auto,
            RootLabelScope::default(),
        )
        .unwrap();
        assert!(result.shaped.is_none());
        assert_eq!(
            result.walk,
            mikui_graphics::walk_app_tree(app.tree(), &registry, &options).unwrap()
        );
        assert!(
            matches!(&result.walk.scene.primitives[..], [Primitive::Text(text)] if text.content == source)
        );
        let pixels = draw(&host, &mut renderer, &result.walk.scene, &*system);
        assert!(pixels.iter().step_by(4).filter(|&&c| c < 240).count() > 40);
    }
}
