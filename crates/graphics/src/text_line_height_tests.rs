//! The line height of painted text, and its agreement with the measured box.
use std::{collections::HashMap, num::NonZeroU16, sync::Arc};

use mikui_core::components::{Component, InputGroup, InputGroupAlign, Mikui, Text, TextField};
use mikui_runtime::{AppTree, NodeId, TextVariant};
use mikui_style::element::{LineClamp, Paragraph};
use mikui_text::{CompositeTextSystem, FontId, HintingMode, TextSystem};
use mikui_vector::{SlugBlobCache, SlugConfig};

use crate::{
    bridge::WgpuRendererRegistry,
    scene::Primitive,
    slug_text::expand_slug_text,
    theme::WgpuTheme,
    types::Size,
    walker::{walk_app_tree, WalkOptions, WalkOutput},
    BlendSpace,
};

const WIDTH: f32 = 100.0;
const WORD: &str = "mmmmmm";
const RHYTHM: Paragraph = Paragraph {
    line_height_em: 20.0 / 14.0,
    balance: false,
};

fn system() -> (CompositeTextSystem, FontId) {
    let mut system = CompositeTextSystem::new();
    let face = system
        .register_sfnt_face(
            Arc::from(include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf").as_slice()),
            0,
        )
        .unwrap();
    (system, face)
}

fn options<'a>(
    width: f32,
    system: &'a dyn TextSystem,
    face: Option<FontId>,
    scroll_offsets: &'a HashMap<NodeId, f32>,
) -> WalkOptions<'a> {
    WalkOptions {
        viewport: Size::new(width, 800.0),
        theme: WgpuTheme::default(),
        text_system: system,
        slug_font_id: face,
        slug_font_id_bold: face,
        slug_font_id_medium: face,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: BlendSpace::Linear,
    }
}

fn walk(tree: &AppTree, width: f32, system: &dyn TextSystem, face: Option<FontId>) -> WalkOutput {
    let offsets = HashMap::new();
    walk_app_tree(
        tree,
        &WgpuRendererRegistry::with_defaults(),
        &options(width, system, face, &offsets),
    )
    .unwrap()
}

fn mount(content: impl Component + 'static) -> (AppTree, NodeId) {
    let (tree, _) = Mikui::new().child(content).into_parts();
    let id = tree.get(tree.root()).unwrap().children[0];
    (tree, id)
}

/// The line height of the one painted `Text` primitive.
fn painted_line(text: Text, paragraph: Option<Paragraph>) -> f32 {
    let (mut tree, id) = mount(text);
    assert_eq!(tree.get(id).unwrap().resolved.unknown_count, 0);
    if let Some(paragraph) = paragraph {
        tree.set_presentation(id, paragraph);
    }
    let (system, _) = system();
    let out = walk(&tree, 800.0, &system, None);
    out.scene
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            Primitive::Text(text) => Some(text.style.line_height_px),
            _ => None,
        })
        .expect("painted text")
}

#[test]
fn every_size_has_its_paired_line() {
    for (class, line) in [
        ("text-xs", 16.0),
        ("text-sm", 20.0),
        ("text-base", 24.0),
        ("text-lg", 28.0),
        ("text-xl", 28.0),
        ("text-2xl", 32.0),
        ("text-3xl", 36.0),
        ("text-4xl", 40.0),
    ] {
        assert_eq!(
            painted_line(Text::new("a").class(class), None),
            line,
            "{class}"
        );
    }
    // A size with no pair keeps the proportional fallback.
    let heading = Text::new("a").variant(TextVariant::Heading1);
    assert_eq!(painted_line(heading, None), 40.0);
}

#[test]
fn leading_classes_scale_the_font_size_in_either_order() {
    for (leading, at_14, at_16) in [
        ("leading-none", 14.0, 16.0),
        ("leading-tight", 17.5, 20.0),
        ("leading-snug", 19.25, 22.0),
        ("leading-normal", 21.0, 24.0),
        ("leading-relaxed", 22.75, 26.0),
    ] {
        for (size, line) in [("text-sm", at_14), ("text-base", at_16)] {
            for class in [format!("{size} {leading}"), format!("{leading} {size}")] {
                let text = Text::new("a").class(class.clone());
                assert_eq!(painted_line(text, None), line, "{class}");
            }
        }
    }
    let last = Text::new("a").class("leading-none text-sm leading-relaxed");
    assert_eq!(painted_line(last, None), 22.75);
}

#[test]
fn a_paragraph_wins_over_the_leading_class() {
    let text = Text::new("a").class("text-sm leading-none");
    assert_eq!(painted_line(text, Some(RHYTHM)), 20.0);
    let relaxed = Paragraph {
        line_height_em: 1.625,
        balance: false,
    };
    let text = Text::new("a").class("text-sm leading-snug");
    assert_eq!(painted_line(text, Some(relaxed)), 22.75);
    let tight = Paragraph {
        line_height_em: 0.05,
        balance: false,
    };
    let text = Text::new("a").class("text-sm");
    assert_eq!(painted_line(text, Some(tight)), 1.0);
}

/// Distinct baselines of the glyph runs inside the painted text.
fn painted_lines(out: &WalkOutput, system: &CompositeTextSystem, face: FontId) -> Vec<f32> {
    let primitives = expand_slug_text(
        &out.scene.primitives,
        Some(face),
        Some(face),
        Some(face),
        HintingMode::None,
        1.0,
        system,
        &mut SlugBlobCache::new(SlugConfig::new(16, 16, 1)),
    );
    let mut baselines: Vec<f32> = primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::SlugGlyph(glyph) => Some(glyph.origin_px[1]),
            _ => None,
        })
        .collect();
    baselines.sort_by(f32::total_cmp);
    baselines.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    baselines
}

fn words(count: usize) -> String {
    vec![WORD; count].join(" ")
}

#[test]
fn measured_height_holds_every_painted_line() {
    let cases = [
        ("text-sm", None, 20.0),
        ("text-sm leading-snug", None, 19.25),
        ("text-sm leading-relaxed", None, 22.75),
        ("text-sm", Some(RHYTHM), 20.0),
        ("text-sm py-2 leading-snug", None, 19.25),
    ];
    let (system, face) = system();
    for (class, paragraph, line) in cases {
        for lines in 1..=3usize {
            let padding = if class.contains("py-2") { 16.0 } else { 0.0 };
            let markup = format!("<strong>{WORD}</strong> {}", words(lines - 1));
            for (kind, content, clamp) in [
                ("plain", Text::new(words(lines)), None),
                ("rich", Text::from_markup(&markup), None),
                ("clamped", Text::new(words(5)), Some(lines)),
            ] {
                let (mut tree, id) = mount(content.class(class));
                if let Some(paragraph) = paragraph {
                    tree.set_presentation(id, paragraph);
                }
                if let Some(clamp) = clamp {
                    let clamp = NonZeroU16::new(clamp as u16).unwrap();
                    tree.set_presentation(id, LineClamp(clamp));
                }
                let out = walk(&tree, WIDTH, &system, Some(face));
                let case = format!("{kind} {class} {paragraph:?} {lines}");
                let rect = out.layouts.iter().find(|l| l.node == id).unwrap().rect;
                assert_eq!(rect.size.height, line * lines as f32 + padding, "{case}");
                let baselines = painted_lines(&out, &system, face);
                assert_eq!(baselines.len(), lines, "{case}");
                for pair in baselines.windows(2) {
                    assert!((pair[1] - pair[0] - line).abs() < 0.01, "{case}");
                }
            }
        }
    }
}

#[test]
fn input_group_text_measures_the_line_it_paints() {
    let (system, face) = system();
    for (class, line) in [("text-sm", 20.0), ("text-xs", 16.0)] {
        let group = InputGroup::new(TextField::new(""))
            .addon_content(InputGroupAlign::BlockEnd, Text::new("addon").class(class));
        let (tree, _) = mount(group);
        let out = walk(&tree, 400.0, &system, Some(face));
        let (rect, style) = out
            .scene
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                Primitive::Text(text) if text.content == "addon" => Some((text.rect, text.style)),
                _ => None,
            })
            .expect("addon text");
        assert_eq!(style.line_height_px, line, "{class}");
        assert_eq!(rect.size.height, line, "{class}");
    }
}

#[cfg(all(native_shell, feature = "opentype-shaping"))]
#[test]
fn retained_labels_use_the_resolved_line() {
    use crate::retained_label::{RetainedViewLabels, RootLabelScope, ViewLabelRequest};
    use mikui_core::components::View;
    use mikui_text::shaping::opentype::bidi::ParagraphDirection;

    let (system, face) = system();
    let system = Arc::new(system);
    for (class, paragraph, line) in [
        ("text-sm leading-snug", None, 19.25),
        (
            "text-sm",
            Some(Paragraph {
                line_height_em: 1.625,
                balance: false,
            }),
            22.75,
        ),
    ] {
        let (mut tree, view) = mount(
            View::new()
                .class("p-2")
                .child(Text::new("office").class(class)),
        );
        let id = tree.get(view).unwrap().children[0];
        if let Some(paragraph) = paragraph {
            tree.set_presentation(id, paragraph);
        }
        let request = ViewLabelRequest {
            node: None,
            labels: RetainedViewLabels {
                system: system.clone(),
                candidates: vec![face],
                direction: ParagraphDirection::Auto,
                scope: RootLabelScope::default(),
            },
        };
        let offsets = HashMap::new();
        let options = options(400.0, &*system, None, &offsets);
        let frame = request
            .try_walk(
                &tree,
                &WgpuRendererRegistry::with_defaults(),
                &options,
                &mut Default::default(),
            )
            .expect("a retained frame");
        assert_eq!(frame.shaped.len(), 1);
        assert_eq!(frame.shaped[0].1.layout().measured().block_height_px, line);
        assert_eq!(frame.snapshot.layout.get(id).unwrap().size.height, line);
    }
}
