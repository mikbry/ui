use std::num::NonZeroU32;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use mikui_core::components::{Mikui, ScrollArea, Table, TableCell, TableRow, Text, View};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_text::{
    BitmapTextSystem, FontId, FontQuery, GlyphCacheKey, GlyphImage, LayoutRun, LayoutSpec,
    TextError, TextSystem,
};

use super::*;
use crate::components::BlendSpace;
use crate::scene::Text as PrimitiveText;
use crate::tessellation::tessellate_primitives;
use crate::theme::WgpuTheme;
use crate::types::GuiTriangle;
use crate::walker::{
    walk_app_tree_windowed_with_snapshot, WalkCache, WalkOptions, WalkOutput, WalkPaint, WalkStats,
};
use crate::{TextStyle, WgpuRendererRegistry};

/// A text system and the registered face the walk and the render pass use.
#[derive(Clone)]
struct Fonts {
    name: &'static str,
    system: Arc<dyn TextSystem>,
    face: Option<FontId>,
    bold: Option<FontId>,
}

fn bitmap() -> Fonts {
    Fonts {
        name: "bitmap",
        system: Arc::new(BitmapTextSystem::new()),
        face: None,
        bold: None,
    }
}

/// Lato with Amiri behind it, shaping right to left labels.
#[cfg(feature = "slug")]
fn sfnt() -> Fonts {
    let mut system = mikui_text::CompositeTextSystem::new();
    let mut face = |bytes: &'static [u8]| system.register_sfnt_face(Arc::from(bytes), 0).unwrap();
    let regular = face(include_bytes!(
        "../../../../text/tests/fixtures/lato/Lato-Regular.ttf"
    ));
    let bold = face(include_bytes!(
        "../../../../text/tests/fixtures/lato/Lato-Bold.ttf"
    ));
    #[cfg(feature = "opentype-shaping")]
    {
        let arabic = face(include_bytes!(
            "../../../../text/tests/fixtures/amiri/Amiri-Regular.ttf"
        ));
        system.set_fallback_chain(regular, &[arabic]).unwrap();
        system.enable_bidi_labels();
    }
    Fonts {
        name: "sfnt",
        system: Arc::new(system),
        face: Some(regular),
        bold: Some(bold),
    }
}

fn every_fonts() -> Vec<Fonts> {
    vec![
        bitmap(),
        #[cfg(feature = "slug")]
        sfnt(),
    ]
}

/// What one window keeps between its walks.
struct Host {
    fonts: Fonts,
    theme: WgpuTheme,
    registry: WgpuRendererRegistry,
    frame: TextSelectionFrame,
    cache: WalkCache,
    state: InteractionState,
    width: f32,
}

impl Host {
    fn new(fonts: Fonts) -> Self {
        Self {
            fonts,
            theme: WgpuTheme::default(),
            registry: WgpuRendererRegistry::with_defaults(),
            frame: TextSelectionFrame::default(),
            cache: WalkCache::new(),
            state: InteractionState::default(),
            width: 600.0,
        }
    }

    fn walk(&mut self, tree: &mut AppTree) -> (WalkOutput, WalkStats) {
        self.frame.lend(&mut self.state);
        let options = WalkOptions {
            viewport: Size::new(self.width, 400.0),
            theme: self.theme,
            text_system: self.fonts.system.as_ref(),
            slug_font_id: self.fonts.face,
            slug_font_id_bold: self.fonts.bold,
            slug_font_id_medium: self.fonts.face,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &self.state.scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let walked = walk_app_tree_windowed_with_snapshot(
            tree,
            &self.registry,
            &options,
            Some(&mut self.cache),
            false,
            WalkPaint {
                selection: Some(&mut self.frame),
                ..WalkPaint::default()
            },
            None,
        )
        .unwrap();
        tree.clear_dirty();
        self.frame.give_back(&mut self.state);
        walked
    }

    fn paint(&mut self, tree: &mut AppTree) -> WalkOutput {
        self.walk(tree).0
    }

    fn select(
        &mut self,
        tree: &mut AppTree,
        container: NodeId,
        from: (NodeId, usize),
        to: (NodeId, usize),
    ) {
        let at = |(node, offset)| TextPosition::at(tree, container, node, offset).unwrap();
        let (from, to) = (at(from), at(to));
        assert!(self.state.set_text_selection(tree, container, from, to));
    }

    fn text_at(&self, tree: &AppTree, out: &WalkOutput, point: Point) -> Option<(NodeId, usize)> {
        self.frame
            .text_at(tree, self.fonts.system.as_ref(), &out.hit_tests, point)
    }

    /// The glyphs the render pass draws for `primitives`: outlines, and the
    /// triangles of the bitmap ones.
    fn ink(&self, primitives: &[Primitive]) -> (Vec<Primitive>, Vec<GuiTriangle>) {
        let text: Vec<Primitive> = primitives
            .iter()
            .filter(|p| !matches!(p, Primitive::Quad(_)))
            .cloned()
            .collect();
        #[cfg(feature = "slug")]
        let text = crate::slug_text::expand_slug_text(
            &text,
            self.fonts.face,
            self.fonts.bold,
            self.fonts.face,
            mikui_text::HintingMode::None,
            1.0,
            self.fonts.system.as_ref(),
            &mut mikui_vector::SlugBlobCache::new(mikui_vector::SlugConfig::new(16, 16, 1)),
        );
        let outlines: Vec<Primitive> = text
            .iter()
            .filter(|p| !matches!(p, Primitive::Text(_) | Primitive::PositionedText { .. }))
            .filter(|p| !matches!(p, Primitive::PushClip(_) | Primitive::PopClip))
            .cloned()
            .collect();
        let rest: Vec<Primitive> = text
            .into_iter()
            .filter(|p| matches!(p, Primitive::Text(_) | Primitive::PositionedText { .. }))
            .collect();
        (
            outlines,
            tessellate_primitives(&rest, self.fonts.system.as_ref(), 1.0),
        )
    }
}

fn text_node(tree: &AppTree, content: &str) -> NodeId {
    tree.nodes()
        .find(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == content))
        .unwrap_or_else(|| panic!("no text {content:?}"))
        .id
}

fn container(tree: &AppTree) -> NodeId {
    tree.get(tree.root()).unwrap().children[0]
}

/// The rectangles of the selection fill.
fn highlights(host: &Host, out: &WalkOutput) -> Vec<Rect> {
    out.scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Quad(quad) if quad.fill == host.theme.tokens.input_selection_fill => {
                Some(quad.rect)
            }
            _ => None,
        })
        .collect()
}

/// Every positioned glyph: its id, where it is, and its color.
fn glyphs(out: &WalkOutput) -> Vec<(u32, u32, f32, f32, Color)> {
    let mut glyphs = Vec::new();
    for primitive in &out.scene.primitives {
        if let Primitive::PositionedText { run, origin, color } = primitive {
            for glyph in &run.glyphs {
                glyphs.push((
                    glyph.glyph_id,
                    glyph.cluster,
                    origin.x + run.origin_x_px + glyph.x_px,
                    origin.y + run.origin_y_px + glyph.y_px,
                    *color,
                ));
            }
        }
    }
    glyphs
}

fn placed(out: &WalkOutput) -> Vec<(u32, u32, f32, f32)> {
    glyphs(out)
        .into_iter()
        .map(|(id, cluster, x, y, _)| (id, cluster, x, y))
        .collect()
}

fn selected_clusters(host: &Host, out: &WalkOutput) -> Vec<u32> {
    glyphs(out)
        .into_iter()
        .filter(|glyph| glyph.4 == host.theme.tokens.primary_foreground)
        .map(|glyph| glyph.1)
        .collect()
}

#[test]
fn a_selectable_box_is_drawn_as_its_plain_primitive_is() {
    let contents = [
        "Mag jumps over the lazy dog",
        "a long line that has to be wrapped onto several lines of the box",
        "AVATAR Toy. 1234567890 fi ffl",
        "two\nlines  with   spaces ",
        "emoji 😀 and 日本 beside letters",
        "שלום עולם mixed with latin",
        "مرحبا بالعالم العربية",
        "averyveryverylongwordwithoutaspace",
        "",
    ];
    for fonts in every_fonts() {
        let host = Host::new(fonts.clone());
        for content in contents {
            let mut tree = AppTree::new();
            let root = tree.root();
            let node = tree
                .push_text(root, content, mikui_runtime::TextVariant::Body, "")
                .unwrap();
            for width in [12.0, 60.0, 130.0, 500.0] {
                for height in [20.0, 40.0, 400.0] {
                    for align in [TextAlign::Start, TextAlign::Center, TextAlign::End] {
                        let rect = Rect::new(Point::new(7.3, 11.6), Size::new(width, height));
                        let shape = TextBox {
                            base_direction: Default::default(),
                            rect,
                            font_size: 14.0,
                            line_height: 20.0,
                            align,
                            weight: FontWeight::Regular,
                            faces: TextFaces {
                                regular: fonts.face,
                                bold: fonts.bold,
                                medium: fonts.face,
                            },
                            plain: true,
                            prepared: None,
                        };
                        let shaped = shape.shape(&tree, node, fonts.system.as_ref());
                        let positioned: Vec<Primitive> = shaped
                            .runs
                            .into_iter()
                            .map(|run| Primitive::PositionedText {
                                run: Arc::new(run),
                                origin: rect.origin,
                                color: Color::rgb(0.0, 0.0, 0.0),
                            })
                            .collect();
                        let plain = [Primitive::Text(PrimitiveText {
                            rect,
                            content: content.to_owned(),
                            style: TextStyle {
                                font_size_px: 14.0,
                                line_height_px: 20.0,
                                color: Color::rgb(0.0, 0.0, 0.0),
                                align,
                                ..WgpuTheme::default().body_style()
                            },
                        })];
                        let name = (fonts.name, content, width, height, align);
                        assert_eq!(host.ink(&positioned), host.ink(&plain), "{name:?}");
                    }
                }
            }
        }
    }
}

fn page(selectable: bool, class: &'static str, content: &'static str) -> Mikui {
    Mikui::new().child(
        View::new()
            .class("flex flex-col w-64")
            .selectable(selectable)
            .child(Text::new(content).class(class)),
    )
}

/// The walk's own glyphs, against an unselectable text and against the same
/// text with part of it selected.
#[test]
fn nothing_moves_when_text_is_selectable_or_selected() {
    for fonts in every_fonts() {
        for (class, content) in [
            ("", "a wrapped paragraph of text that takes several lines"),
            (
                "text-center",
                "centred text over more than one single line here",
            ),
            (
                "underline",
                "underlined words over more than one line of text",
            ),
            ("text-sm font-semibold", "שלום עולם"),
            ("px-4 py-2 border", "padded and bordered"),
        ] {
            let name = (fonts.name, class, content);
            // An underline is a presentation value, not a class.
            let underline = |app: &mut Mikui| {
                if class == "underline" {
                    let tree = app.tree_mut();
                    let text = text_node(tree, content);
                    tree.set_presentation(text, mikui_style::element::Underline::AUTO);
                }
            };
            let class_name = if class == "underline" { "" } else { class };
            let mut plain = page(false, class_name, content);
            underline(&mut plain);
            let plain = Host::new(fonts.clone()).paint(plain.tree_mut());
            let mut app = page(true, class_name, content);
            underline(&mut app);
            let tree = app.tree_mut();
            let mut host = Host::new(fonts.clone());
            let resting = host.paint(tree);
            assert_eq!(plain.layouts, resting.layouts, "{name:?}");
            assert_eq!(plain.hit_tests, resting.hit_tests, "{name:?}");
            assert_eq!(
                host.ink(&plain.scene.primitives),
                host.ink(&resting.scene.primitives)
            );

            let text = text_node(tree, content);
            let end = content.len();
            let mut start = end / 3;
            while !content.is_char_boundary(start) {
                start += 1;
            }
            host.select(tree, container(tree), (text, start), (text, end));
            let selected = host.paint(tree);
            assert!(!highlights(&host, &selected).is_empty(), "{name:?}");
            assert!(!selected_clusters(&host, &selected).is_empty(), "{name:?}");
            // The same glyphs at the same places, none twice.
            assert_eq!(placed(&resting), placed(&selected), "{name:?}");
            // Underlines keep their places; only their color is split.
            let lines = |out: &WalkOutput| {
                let mut lines: Vec<(f32, f32, f32)> = Vec::new();
                for primitive in &out.scene.primitives {
                    let Primitive::Quad(quad) = primitive else {
                        continue;
                    };
                    if quad.rect.size.height > 3.0 {
                        continue;
                    }
                    match lines.iter_mut().find(|line| line.0 == quad.rect.origin.y) {
                        Some(line) => {
                            line.1 = line.1.min(quad.rect.origin.x);
                            line.2 = line.2.max(quad.rect.width_end());
                        }
                        None => lines.push((
                            quad.rect.origin.y,
                            quad.rect.origin.x,
                            quad.rect.width_end(),
                        )),
                    }
                }
                lines
            };
            assert_eq!(lines(&resting), lines(&selected), "{name:?}");
            if class == "underline" {
                assert!(lines(&resting).len() > 1, "{name:?}");
                // The selected part of a line is drawn in the selected color.
                let color = host.theme.tokens.primary_foreground;
                assert!(selected
                    .scene
                    .primitives
                    .iter()
                    .any(|p| matches!(p, Primitive::Quad(q) if q.fill == color)));
            }
        }
    }
}

fn three_texts() -> Mikui {
    Mikui::new().child(
        View::new()
            .class("flex flex-col")
            .selectable(true)
            .child(Text::new("first text"))
            .child(Text::new("not this").selectable(false))
            .child(Text::new("middle text"))
            .child(Text::from_markup("plain <b>bold</b> end"))
            .child(Text::new("last text")),
    )
}

#[test]
fn a_selection_over_several_texts_paints_each_part() {
    for fonts in every_fonts() {
        for theme in [WgpuTheme::default(), WgpuTheme::dark()] {
            let mut app = three_texts();
            let tree = app.tree_mut();
            let mut host = Host::new(fonts.clone());
            host.theme = theme;
            let resting = host.paint(tree);
            let (first, last) = (text_node(tree, "first text"), text_node(tree, "last text"));
            host.select(tree, container(tree), (first, 6), (last, 4));
            let out = host.paint(tree);
            assert_eq!(placed(&resting), placed(&out), "{}", fonts.name);
            // The first in part, the two between in full, the last in part.
            let areas = highlights(&host, &out);
            assert_eq!(areas.len(), 4, "{} {areas:?}", fonts.name);
            let rect = |content| {
                let node = text_node(tree, content);
                out.layouts.iter().find(|l| l.node == node).unwrap().rect
            };
            assert!(areas[0].origin.x > rect("first text").origin.x + 1.0);
            assert_eq!(areas[1].origin.x, rect("middle text").origin.x);
            assert_eq!(areas[3].origin.x, rect("last text").origin.x);
            assert!(areas[3].size.width < areas[1].size.width);
            let skipped = rect("not this");
            assert!(areas
                .iter()
                .all(|a| a.origin.y >= skipped.height_end() || a.height_end() <= skipped.origin.y));
            // Each highlight is under its glyphs.
            let primitives = &out.scene.primitives;
            let fill = host.theme.tokens.input_selection_fill;
            let quad = primitives
                .iter()
                .position(|p| matches!(p, Primitive::Quad(q) if q.fill == fill))
                .unwrap();
            assert!(matches!(
                primitives[quad + 1],
                Primitive::Quad(_) | Primitive::PositionedText { .. }
            ));
            let selected = selected_clusters(&host, &out);
            // "text" + "middle text" + "plain bold end" + "last"
            let spaces = |n: &str| n.chars().filter(|&c| c != ' ').count();
            let drawn = glyphs(&out)
                .into_iter()
                .filter(|g| g.4 == host.theme.tokens.primary_foreground && g.0 != u32::from(' '))
                .count();
            assert!(!selected.is_empty());
            if fonts.face.is_none() {
                assert_eq!(
                    drawn,
                    ["text", "middle text", "plain bold end", "last"]
                        .iter()
                        .map(|s| spaces(s))
                        .sum::<usize>()
                );
            }
            // Rich runs index the whole source.
            let rich = text_node(tree, "plain bold end");
            assert_eq!(
                host.state.copied_text(tree).as_deref(),
                Some("text\nmiddle text\nplain bold end\nlast")
            );
            host.select(tree, container(tree), (rich, 6), (rich, 10));
            let bold = host.paint(tree);
            assert_eq!(selected_clusters(&host, &bold), [6, 7, 8, 9]);
        }
    }
}

#[test]
fn wrapped_lines_are_highlighted_where_their_glyphs_are_and_found_there() {
    for fonts in every_fonts() {
        for (class, rtl) in [("text-center", false), ("", true), ("", false)] {
            let content = "one two three four five six seven eight nine ten";
            let mut app = Mikui::new().child(
                View::new()
                    .class("flex flex-col w-32")
                    .selectable(true)
                    .child(Text::new(content).class(class)),
            );
            if rtl {
                // Right to left is what aligns a text to the end.
                let tree = app.tree_mut();
                let view = container(tree);
                tree.set_direction(view, Some(mikui_runtime::Direction::Rtl));
            }
            let tree = app.tree_mut();
            let mut host = Host::new(fonts.clone());
            host.paint(tree);
            let text = text_node(tree, content);
            host.select(tree, container(tree), (text, 0), (text, content.len()));
            let out = host.paint(tree);
            let areas = highlights(&host, &out);
            assert!(areas.len() > 2, "{areas:?}");
            // The edge or middle that the lines share.
            let shared = |area: &Rect| match (class, rtl) {
                ("text-center", _) => area.origin.x + area.size.width / 2.0,
                (_, true) => area.width_end(),
                _ => area.origin.x,
            };
            assert!(
                areas
                    .iter()
                    .all(|area| (shared(area) - shared(&areas[0])).abs() < 0.6),
                "{} {class} {rtl} {areas:?}",
                fonts.name
            );
            for (_, cluster, x, y, _) in glyphs(&out) {
                let area = areas.iter().find(|a| {
                    a.origin.y <= y
                        && y < a.height_end()
                        && x + 0.5 >= a.origin.x
                        && x < a.width_end()
                });
                assert!(
                    area.is_some(),
                    "{} {class} {cluster} {x} {y} {areas:?}",
                    fonts.name
                );
                // Left of a glyph's middle is the offset before it.
                let area = area.unwrap();
                let point = Point::new(x + 1.0, area.origin.y + area.size.height / 2.0);
                assert_eq!(
                    host.text_at(tree, &out, point),
                    Some((text, cluster as usize)),
                    "{} {class}",
                    fonts.name
                );
            }
        }
    }
}

#[cfg(all(feature = "slug", feature = "opentype-shaping"))]
#[test]
fn right_to_left_and_mixed_lines_select_by_cluster() {
    for content in [
        "السلام عليكم",
        "abc שלום עולם def",
        "السلام عليكم ورحمة الله وبركاته السلام عليكم ورحمة الله وبركاته",
    ] {
        let mut app = Mikui::new().child(
            View::new()
                .class("flex flex-col w-40")
                .selectable(true)
                .child(Text::new(content)),
        );
        let tree = app.tree_mut();
        let mut host = Host::new(sfnt());
        let resting = host.paint(tree);
        let text = text_node(tree, content);
        let chars: Vec<(usize, char)> = content.char_indices().collect();
        let middle = chars[chars.len() / 2].0;
        host.select(tree, container(tree), (text, 0), (text, middle));
        let out = host.paint(tree);
        assert_eq!(placed(&resting), placed(&out), "{content}");
        // A selected glyph names a character before the end of the range.
        let selected = selected_clusters(&host, &out);
        assert!(!selected.is_empty(), "{content}");
        assert!(
            selected.iter().all(|&c| chars[c as usize].0 < middle),
            "{content}"
        );
        assert!(glyphs(&out)
            .iter()
            .filter(|g| g.4 != host.theme.tokens.primary_foreground)
            .all(
                |g| chars[g.1 as usize].0 + chars[g.1 as usize].1.len_utf8() > middle
                    || chars[g.1 as usize].1 == ' '
            ));
        let areas = highlights(&host, &out);
        for (_, _, x, y, _) in glyphs(&out)
            .into_iter()
            .filter(|g| g.4 == host.theme.tokens.primary_foreground)
        {
            assert!(
                areas.iter().any(|a| x + 1.0 >= a.origin.x
                    && x <= a.width_end()
                    && (a.origin.y - 8.0..a.height_end() + 8.0).contains(&y)),
                "{content} {x} {y} {areas:?}"
            );
        }
    }
}

#[test]
fn a_scrolled_or_transformed_highlight_stays_on_its_text() {
    let mut app = Mikui::new().child(
        View::new().selectable(true).child(
            ScrollArea::new()
                .class("h-24")
                .child(Text::new("alpha"))
                .child(Text::new("beta"))
                .child(View::new().class("flex flex-col h-96")),
        ),
    );
    let tree = app.tree_mut();
    let mut host = Host::new(bitmap());
    let out = host.paint(tree);
    let beta = text_node(tree, "beta");
    let area = tree.get(container(tree)).unwrap().children[0];
    host.select(tree, container(tree), (beta, 0), (beta, 4));
    let before = host.paint(tree);
    host.state.scroll_offsets.insert(area, 12.0);
    let after = host.paint(tree);
    let (a, b) = (highlights(&host, &before)[0], highlights(&host, &after)[0]);
    assert_eq!((a.origin.x, a.origin.y - 12.0), (b.origin.x, b.origin.y));
    let point = Point::new(b.origin.x + 1.0, b.origin.y + 2.0);
    assert_eq!(host.text_at(tree, &after, point), Some((beta, 0)));
    // Above the scroll area's clip, the text that is scrolled there is not found.
    host.state.scroll_offsets.insert(area, 30.0);
    let hidden = host.paint(tree);
    let moved = highlights(&host, &hidden)[0];
    let clipped = Point::new(moved.origin.x + 1.0, moved.origin.y + 1.0);
    assert!(
        clipped.y
            < out
                .layouts
                .iter()
                .find(|l| l.node == area)
                .unwrap()
                .rect
                .origin
                .y
    );
    assert_eq!(host.text_at(tree, &hidden, clipped), None);

    // A transformed ancestor. (Hit testing compares a scroll clip inside a
    // transform with the screen point, so this one has no scroll area.)
    let mut app = Mikui::new().child(
        View::new()
            .class("flex flex-col")
            .selectable(true)
            .child(Text::new("alpha"))
            .child(Text::new("beta")),
    );
    let tree = app.tree_mut();
    let mut host = Host::new(bitmap());
    host.paint(tree);
    let beta = text_node(tree, "beta");
    host.select(tree, container(tree), (beta, 0), (beta, 4));
    assert!(tree.set_scale(container(tree), 2.0));
    let scaled = host.paint(tree);
    let areas = highlights(&host, &scaled);
    let Some(Primitive::PushTransform(transform)) = scaled
        .scene
        .primitives
        .iter()
        .find(|p| matches!(p, Primitive::PushTransform(_)))
    else {
        panic!("no transform");
    };
    let on_screen = crate::types::Affine2::around_pivot(transform.pivot, 0.0, 2.0)
        .apply(Point::new(areas[0].origin.x + 1.0, areas[0].origin.y + 8.0));
    assert_eq!(host.text_at(tree, &scaled, on_screen), Some((beta, 0)));
}

#[test]
fn a_drag_takes_the_nearest_line_of_the_nearest_text() {
    let mut app = Mikui::new().child(
        View::new()
            .class("flex flex-col gap-8 p-8 w-64")
            .selectable(true)
            .child(Text::new("upper"))
            .child(Text::new("lower line")),
    );
    let tree = app.tree_mut();
    let mut host = Host::new(bitmap());
    let out = host.paint(tree);
    let (upper, lower) = (text_node(tree, "upper"), text_node(tree, "lower line"));
    let container = container(tree);
    let rect = |node| out.layouts.iter().find(|l| l.node == node).unwrap().rect;
    let system = host.fonts.system.clone();
    let at = |point| {
        host.frame.position_in(
            tree,
            system.as_ref(),
            container,
            Some(rect(container)),
            point,
        )
    };
    let node = |node, offset| Some(TextPosition::Node { node, offset });
    let (a, b) = (rect(upper), rect(lower));
    assert_eq!(
        at(Point::new(300.0, rect(container).origin.y - 1.0)),
        node(upper, 0)
    );
    assert_eq!(
        at(Point::new(0.0, rect(container).height_end() + 1.0)),
        node(lower, 10)
    );
    // Below the upper text and nearer to it, far to the right.
    assert_eq!(at(Point::new(600.0, a.height_end() + 2.0)), node(upper, 5));
    assert_eq!(at(Point::new(0.0, b.origin.y - 2.0)), node(lower, 0));
    assert_eq!(
        at(Point::new(b.origin.x + 1.0, b.origin.y + 2.0)),
        node(lower, 0)
    );
    assert_eq!(
        host.text_at(tree, &out, Point::new(600.0, a.origin.y)),
        None
    );
    // What a node over the text covers is not found.
    let point = Point::new(a.origin.x + 1.0, a.origin.y + 2.0);
    assert_eq!(host.text_at(tree, &out, point), Some((upper, 0)));
    let mut covered = out.hit_tests.clone();
    covered.push(HitTestEntry {
        node: lower,
        value_rect: None,
        ..text_entry(lower, rect(container))
    });
    assert_eq!(
        host.frame.text_at(tree, system.as_ref(), &covered, point),
        None
    );
}

#[test]
fn preformatted_text_is_neither_highlighted_nor_copied() {
    let mut app = Mikui::new().child(
        View::new()
            .selectable(true)
            .child(Text::new("before"))
            .child(mikui_core::components::CodeBlock::new("let code = 1;"))
            .child(Text::new("after")),
    );
    let tree = app.tree_mut();
    let container = container(tree);
    let mut host = Host::new(bitmap());
    host.paint(tree);
    assert!(host.state.select_all(tree, container));
    let out = host.paint(tree);
    let copied = host.state.copied_text(tree).unwrap();
    assert!(!copied.contains("let code"), "{copied}");
    let preformatted = tree
        .nodes()
        .find(|node| {
            tree.presentation::<mikui_style::element::PreformattedText>(node.id)
                .is_some()
        })
        .unwrap()
        .id;
    assert!(!mikui_core::text_selection::takes_part(tree, preformatted));
    let rect = out
        .layouts
        .iter()
        .find(|l| l.node == preformatted)
        .unwrap()
        .rect;
    assert!(highlights(&host, &out)
        .iter()
        .all(|a| a.origin.y >= rect.height_end() || a.height_end() <= rect.origin.y));
    assert!(!host.frame.painted.borrow().contains_key(&preformatted));
}

fn two_sections() -> Mikui {
    let section = |name: &'static str| {
        View::new()
            .class("flex flex-col")
            .child(Text::new(name))
            .child(View::new().child(Text::new("more")))
    };
    Mikui::new().child(
        View::new()
            .class("flex flex-col")
            .selectable(true)
            .child(section("one"))
            .child(section("two"))
            .child(section("three")),
    )
}

#[test]
fn cached_subtrees_follow_the_selection_and_the_others_are_served() {
    let mut app = two_sections();
    let tree = app.tree_mut();
    let mut host = Host::new(bitmap());
    let container = container(tree);
    let (one, two) = (text_node(tree, "one"), text_node(tree, "two"));
    let shows = |host: &mut Host, tree: &mut AppTree, areas: usize, counts: (u32, u32)| {
        let (out, stats) = host.walk(tree);
        assert_eq!(highlights(host, &out).len(), areas);
        // What the cache served is what a walk without it paints.
        let cache = std::mem::take(&mut host.cache);
        let fresh = host.paint(tree);
        host.cache = cache;
        assert_eq!(out, fresh);
        assert_eq!((stats.walked, stats.reused), counts, "{areas}");
    };
    // The container, then nothing below it.
    shows(&mut host, tree, 0, (13, 0));
    shows(&mut host, tree, 0, (0, 1));
    host.select(tree, container, (one, 0), (one, 2));
    // The path to "one"; its sibling and the other sections are served.
    shows(&mut host, tree, 1, (3, 3));
    host.select(tree, container, (one, 0), (two, 2));
    shows(&mut host, tree, 3, (7, 2));
    host.state.clear_text_selection();
    shows(&mut host, tree, 0, (7, 2));
    shows(&mut host, tree, 0, (0, 1));
}

/// Counts the layouts of a composite system.
struct Counting {
    system: Arc<dyn TextSystem>,
    layouts: AtomicUsize,
}

impl TextSystem for Counting {
    fn font_registry_revision(&self) -> Option<mikui_text::FontRegistryRevision> {
        self.system.font_registry_revision()
    }
    fn resolve_font(&self, query: &FontQuery) -> Option<FontId> {
        self.system.resolve_font(query)
    }
    fn register_font_bytes(&self, bytes: Arc<[u8]>, index: u32) -> Result<FontId, TextError> {
        self.system.register_font_bytes(bytes, index)
    }
    fn layout(&self, text: &str, spec: &LayoutSpec, width: Option<f32>) -> Vec<LayoutRun> {
        self.layouts.fetch_add(1, Ordering::Relaxed);
        self.system.layout(text, spec, width)
    }
    fn rasterize(&self, key: GlyphCacheKey) -> Result<GlyphImage, TextError> {
        self.system.rasterize(key)
    }
    fn glyph_outline(
        &self,
        key: &mikui_text::OutlineKey,
    ) -> Result<mikui_text::GlyphOutline, TextError> {
        self.system.glyph_outline(key)
    }
    fn sfnt_face(&self, id: FontId) -> Option<&mikui_text::SfntFace> {
        self.system.sfnt_face(id)
    }
    fn families(&self) -> Vec<String> {
        self.system.families()
    }
}

fn table(selectable: bool) -> Mikui {
    Mikui::new().child(
        View::new().selectable(selectable).child(
            ScrollArea::windowed(10_000, NonZeroU32::new(24).unwrap(), |row| {
                View::new()
                    .class("flex gap-4")
                    .child(Text::new(format!("row {row}")))
                    .child(Text::new("name"))
                    .child(Text::new("state"))
            })
            .class("h-96"),
        ),
    )
}

/// The same with rows of table cells.
fn cells(selectable: bool) -> Mikui {
    Mikui::new().child(
        View::new().selectable(selectable).child(
            ScrollArea::windowed(10_000, NonZeroU32::new(24).unwrap(), |row| {
                Table::new().row(
                    TableRow::new()
                        .cell(TableCell::text(format!("row {row}")))
                        .cell(TableCell::text("name"))
                        .cell(TableCell::text(""))
                        .cell(TableCell::text("state")),
                )
            })
            .class("h-96"),
        ),
    )
}

/// Layouts and walked nodes of each frame of a scroll, the render pass's
/// expansion and tessellation included.
fn scroll(fonts: &Fonts, mut app: Mikui) -> Vec<(usize, u32, u32)> {
    let counting = Arc::new(Counting {
        system: fonts.system.clone(),
        layouts: AtomicUsize::new(0),
    });
    let mut host = Host::new(Fonts {
        system: counting.clone(),
        ..fonts.clone()
    });
    let tree = app.tree_mut();
    let area = tree.get(container(tree)).unwrap().children[0];
    [0.0, 0.0, 10.0, 240.0, 5_000.0]
        .into_iter()
        .map(|offset| {
            host.state.scroll_offsets.insert(area, offset);
            let before = counting.layouts.load(Ordering::Relaxed);
            let (out, stats) = host.walk(tree);
            host.ink(&out.scene.primitives);
            let layouts = counting.layouts.load(Ordering::Relaxed) - before;
            (layouts, stats.walked, stats.reused)
        })
        .collect()
}

#[test]
fn a_selectable_table_costs_no_more_layouts_or_walked_nodes() {
    for fonts in every_fonts() {
        for page in [table, cells] {
            let plain = scroll(&fonts, page(false));
            let selectable = scroll(&fonts, page(true));
            println!("{} plain {plain:?} selectable {selectable:?}", fonts.name);
            for (plain, selectable) in plain.iter().zip(&selectable) {
                assert!(selectable.0 <= plain.0, "{}", fonts.name);
                assert_eq!((selectable.1, selectable.2), (plain.1, plain.2));
            }
        }
    }
}

#[test]
fn rows_that_scroll_into_a_selection_are_highlighted() {
    let mut app = table(true);
    let tree = app.tree_mut();
    let container = container(tree);
    let area = tree.get(container).unwrap().children[0];
    let mut host = Host::new(bitmap());
    host.paint(tree);
    assert!(host.state.select_all(tree, container));
    for offset in [0.0, 5_000.0, 120_000.0] {
        host.state.scroll_offsets.insert(area, offset);
        let out = host.paint(tree);
        // Every painted text of the window is selected.
        assert!(!glyphs(&out).is_empty());
        assert!(glyphs(&out)
            .iter()
            .all(|g| g.4 == host.theme.tokens.primary_foreground));
        assert!(!highlights(&host, &out).is_empty());
    }
}

#[test]
fn a_highlight_leaves_the_shimmer_on_the_glyphs() {
    for fonts in every_fonts() {
        let content = "shimmering words";
        let mut app = page(true, "", content);
        let tree = app.tree_mut();
        let text = text_node(tree, content);
        tree.set_presentation(text, mikui_style::element::Shimmer);
        let mut host = Host::new(fonts);
        host.registry.animation_seconds = Some(0.6);
        let resting = host.paint(tree);
        host.select(tree, container(tree), (text, 0), (text, 10));
        let out = host.paint(tree);
        // Every strip repeats the glyphs; the highlight is painted once, under
        // all of them.
        assert_eq!(highlights(&host, &out).len(), 1);
        let strips = |out: &WalkOutput| {
            out.scene
                .primitives
                .iter()
                .filter(|p| matches!(p, Primitive::PushClip(_)))
                .count()
        };
        assert!(strips(&out) > 2);
        assert_eq!(strips(&out), strips(&resting));
        let distinct = |out: &WalkOutput| {
            let mut glyphs = placed(out);
            glyphs.sort_by(|a, b| a.3.total_cmp(&b.3).then(a.2.total_cmp(&b.2)));
            glyphs.dedup();
            glyphs
        };
        assert_eq!(distinct(&resting), distinct(&out));
    }
}

#[test]
fn an_ellipsis_is_selected_with_the_text_it_hides() {
    for fonts in every_fonts() {
        let content = "a long line that does not fit";
        let mut tree = AppTree::new();
        let root = tree.root();
        let node = tree
            .push_text(root, content, mikui_runtime::TextVariant::Body, "")
            .unwrap();
        let shape = TextBox {
            base_direction: Default::default(),
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(90.0, 20.0)),
            font_size: 14.0,
            line_height: 20.0,
            align: TextAlign::Start,
            weight: FontWeight::Regular,
            faces: TextFaces {
                regular: fonts.face,
                bold: fonts.bold,
                medium: fonts.face,
            },
            plain: true,
            prepared: None,
        };
        let shaped = shape.shape(&tree, node, fonts.system.as_ref());
        let count = content.len() as u32;
        let run = shaped
            .runs
            .iter()
            .find(|run| run.glyphs.iter().any(|g| g.cluster >= count))
            .expect("an ellipsis");
        let dot = run.glyphs.iter().find(|g| g.cluster >= count).unwrap();
        let baseline = run.line_y_baseline_px;
        let lines = shaped.lines(&tree, node);
        assert!(lines.selects(baseline, dot.cluster, &(0..content.len())));
        assert!(!lines.selects(baseline, dot.cluster, &(0..3)));
    }
}

fn scaled_over(content: &'static str) -> View {
    View::new().class("flex flex-col").child(Text::new(content))
}

/// The position for a drag in `content` near the start of its line, at the
/// right edge when `rtl`.
fn position_near(
    host: &Host,
    tree: &AppTree,
    out: &WalkOutput,
    content: &str,
    rtl: bool,
) -> (Point, Option<TextPosition>) {
    let node = text_node(tree, content);
    let rect = out.layouts.iter().find(|l| l.node == node).unwrap().rect;
    let x = if rtl {
        rect.width_end() - 9.0
    } else {
        rect.origin.x + 9.0
    };
    let point = Point::new(x, rect.origin.y + rect.size.height / 2.0);
    let container = container(tree);
    let bounds = out
        .layouts
        .iter()
        .find(|l| l.node == container)
        .unwrap()
        .rect;
    let position = host.frame.position_in(
        tree,
        host.fonts.system.as_ref(),
        container,
        Some(bounds),
        point,
    );
    (point, position)
}

/// The drag position in the upper of two texts is what it is without the
/// other, also when `scroll` moves them in a ScrollArea.
fn assert_topmost(fonts: Fonts, content: &'static str, rtl: bool, scroll: bool) {
    let name = (fonts.name, content, scroll);
    let covered = View::new()
        .class("flex flex-col")
        .child(scaled_over("covered covered covered"));
    let top = Text::new(content);
    let space = || View::new().class("flex flex-col h-16");
    let view = View::new().class("flex flex-col w-64").selectable(true);
    let view = if scroll {
        view.child(
            ScrollArea::new()
                .class("h-48")
                .child(space())
                .child(covered)
                .child(top)
                .child(View::new().class("flex flex-col h-96")),
        )
    } else {
        view.child(space()).child(covered).child(top)
    };
    let mut app = Mikui::new().child(view);
    let tree = app.tree_mut();
    let container = container(tree);
    if rtl {
        tree.set_direction(container, Some(mikui_runtime::Direction::Rtl));
    }
    let mut host = Host::new(fonts);
    host.paint(tree);
    let offset = if scroll { 8.0 } else { 0.0 };
    if scroll {
        let area = tree.get(container).unwrap().children[0];
        host.state.scroll_offsets.insert(area, offset);
    }
    let out = host.paint(tree);
    let (point, _) = position_near(&host, tree, &out, content, rtl);
    let at = |host: &Host, tree: &AppTree, out: &WalkOutput| {
        let bounds = out
            .layouts
            .iter()
            .find(|l| l.node == container)
            .unwrap()
            .rect;
        host.frame.position_in(
            tree,
            host.fonts.system.as_ref(),
            container,
            Some(bounds),
            point,
        )
    };
    let alone = at(&host, tree, &out);
    let top = text_node(tree, content);
    assert!(
        matches!(alone, Some(TextPosition::Node { node, .. }) if node == top),
        "{name:?} {alone:?}"
    );
    let under = text_node(tree, "covered covered covered");
    let wrapper = tree.get(under).unwrap().parent.unwrap();
    assert!(tree.set_scale(wrapper, 3.0));
    let out = host.paint(tree);
    assert_eq!(
        host.text_at(tree, &out, point).map(|(node, _)| node),
        Some(top),
        "{name:?}"
    );
    assert_eq!(at(&host, tree, &out), alone, "{name:?}");
}

#[test]
fn a_drag_position_is_in_the_topmost_text_under_the_point() {
    for fonts in every_fonts() {
        for scroll in [false, true] {
            assert_topmost(fonts.clone(), "upper words here", false, scroll);
        }
    }
}

#[cfg(all(feature = "slug", feature = "opentype-shaping"))]
#[test]
fn a_drag_position_is_in_the_topmost_right_to_left_text() {
    for content in ["السلام عليكم", "שלום עולם"] {
        for scroll in [false, true] {
            assert_topmost(sfnt(), content, true, scroll);
        }
    }
}

#[test]
fn a_drag_position_skips_the_part_of_a_text_that_is_clipped_away() {
    let mut app = Mikui::new().child(
        View::new()
            .class("flex flex-col")
            .selectable(true)
            .child(Text::new("above"))
            .child(
                ScrollArea::new()
                    .class("h-24")
                    .child(Text::new("scrolled away"))
                    .child(View::new().class("flex flex-col h-96")),
            ),
    );
    let tree = app.tree_mut();
    let container = container(tree);
    let mut host = Host::new(bitmap());
    host.paint(tree);
    let above = text_node(tree, "above");
    let area = tree.get(container).unwrap().children[1];
    // The scrolled text is painted where the one above is, and clipped there.
    host.state.scroll_offsets.insert(area, 20.0);
    let out = host.paint(tree);
    let (_, position) = position_near(&host, tree, &out, "above", false);
    assert!(
        matches!(position, Some(TextPosition::Node { node, .. }) if node == above),
        "{position:?}"
    );
}
