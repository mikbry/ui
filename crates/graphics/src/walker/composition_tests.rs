//! The canvas walk's composition mark and painted caret rect.

use std::collections::HashMap;
use std::sync::Arc;

use mikui_core::components::{Mikui, ScrollArea, TextField, TextFieldKind, Textarea, View};
use mikui_runtime::{AppTree, NodeId};
use mikui_text::{
    BitmapTextSystem, FontId, FontQuery, GlyphCacheKey, GlyphImage, LayoutRun, LayoutSpec,
    TextCluster, TextError, TextSystem,
};

use super::{walk_app_tree_windowed_with_focus, Composing, WalkOptions, WalkOutput};
use crate::scene::{Primitive, SelectionPass};
use crate::theme::WgpuTheme;
use crate::types::{Point, Rect, Size};
use crate::WgpuRendererRegistry;

struct Walk<'a> {
    composing: Option<Composing>,
    offsets: &'a HashMap<NodeId, f32>,
    caret_visible: bool,
}

fn walk(tree: &mut AppTree, composing: Option<Composing>) -> WalkOutput {
    Walk {
        composing,
        offsets: &HashMap::new(),
        caret_visible: true,
    }
    .run(tree)
}

impl Walk<'_> {
    fn run(self, tree: &mut AppTree) -> WalkOutput {
        self.run_with(tree, &BitmapTextSystem::new())
    }

    fn run_with(self, tree: &mut AppTree, system: &dyn TextSystem) -> WalkOutput {
        let viewport = Size::new(400.0, 300.0);
        let options = WalkOptions {
            viewport,
            theme: WgpuTheme::default(),
            text_system: system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: self.caret_visible,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: self.offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: crate::BlendSpace::Linear,
        };
        let focus = tree.focused_text_field();
        walk_app_tree_windowed_with_focus(
            tree,
            &WgpuRendererRegistry::with_defaults(),
            &options,
            focus,
            Rect::new(Point::new(0.0, 0.0), viewport),
            None,
            false,
            None,
            None,
            None,
            self.composing,
        )
        .unwrap()
        .0
    }
}

/// The first text field or textarea, focused with its caret at `caret`.
fn focus_editor(core: &mut Mikui, caret: usize) -> NodeId {
    let tree = core.tree_mut();
    let editor = tree
        .nodes()
        .find(|node| match &node.kind {
            mikui_runtime::NodeKind::TextField(_) => true,
            mikui_runtime::NodeKind::Custom { type_name, .. } => type_name == "textarea",
            _ => false,
        })
        .map(|node| node.id)
        .unwrap();
    if matches!(
        tree.get(editor).unwrap().kind,
        mikui_runtime::NodeKind::TextField(_)
    ) {
        let value = match &tree.get(editor).unwrap().kind {
            mikui_runtime::NodeKind::TextField(field) => field.value.clone(),
            _ => unreachable!(),
        };
        tree.set_text_field_state(editor, &value, caret, None, "", false);
    } else {
        mikui_core::components::textarea::edit(tree, editor, |state| {
            *state = mikui_core::headless::TextareaEditState::from_parts(
                state.text().to_owned(),
                caret,
                None,
            )
        });
    }
    tree.focus_text_field(editor);
    editor
}

fn mark(node: NodeId, start: usize, end: usize) -> Option<Composing> {
    Some(Composing {
        node,
        range: (start, end),
        selection: None,
        show_caret: true,
    })
}

/// Quads in the caret's colour that are one pixel high.
fn underlines(out: &WalkOutput) -> Vec<Rect> {
    let color = WgpuTheme::default().input(true).caret_color;
    out.scene
        .primitives
        .iter()
        .filter_map(|p| match p {
            Primitive::Quad(q) if q.fill == color && q.rect.size.height == 1.0 => Some(q.rect),
            _ => None,
        })
        .collect()
}

fn painted_carets(out: &WalkOutput) -> Vec<Rect> {
    let color = WgpuTheme::default().input(true).caret_color;
    out.scene
        .primitives
        .iter()
        .filter_map(|p| match p {
            Primitive::Quad(q) if q.fill == color && q.rect.size.height > 1.0 => Some(q.rect),
            _ => None,
        })
        .collect()
}

#[test]
fn a_textarea_underlines_the_composing_text_of_one_line() {
    let mut core = Mikui::new().child(Textarea::new("ab cd ef"));
    let editor = focus_editor(&mut core, 5);
    let out = walk(core.tree_mut(), mark(editor, 3, 5));
    let lines = underlines(&out);
    assert_eq!(lines.len(), 1);
    let caret = painted_carets(&out)[0];
    assert_eq!(out.caret_rect, Some(caret));
    // The underline ends where the caret stands, on the bottom of its line.
    assert!((lines[0].width_end() - caret.origin.x).abs() < 0.01);
    assert!(lines[0].size.width > 1.0);
    assert!((lines[0].height_end() - caret.height_end()).abs() < 0.01);
}

#[test]
fn a_textarea_underlines_composing_text_over_two_lines() {
    let mut core = Mikui::new().child(Textarea::new("abcd\nefgh"));
    let editor = focus_editor(&mut core, 7);
    let out = walk(core.tree_mut(), mark(editor, 2, 7));
    let lines = underlines(&out);
    assert_eq!(lines.len(), 2);
    let caret = painted_carets(&out)[0];
    assert!(lines[0].origin.y < lines[1].origin.y);
    assert!(lines[0].origin.x > lines[1].origin.x);
    assert!((lines[1].width_end() - caret.origin.x).abs() < 0.01);
}

#[test]
fn a_scrolled_textarea_underlines_and_reports_the_caret_where_painted() {
    let value = "one\ntwo\nthree\nfour";
    let mut core = Mikui::new().child(Textarea::new(value).rows(1));
    let editor = focus_editor(&mut core, value.len());
    let out = walk(core.tree_mut(), mark(editor, value.len() - 4, value.len()));
    let lines = underlines(&out);
    assert_eq!(lines.len(), 1);
    let caret = out.caret_rect.expect("the scrolled caret is on screen");
    assert_eq!(caret, painted_carets(&out)[0]);
    assert!((lines[0].width_end() - caret.origin.x).abs() < 0.01);
    let bounds = out
        .hit_tests
        .iter()
        .find(|h| h.node == editor)
        .unwrap()
        .rect;
    assert!(caret.origin.y >= bounds.origin.y && caret.height_end() <= bounds.height_end());
}

#[test]
fn a_text_field_underlines_the_marked_text() {
    let mut core = Mikui::new().child(TextField::new("ab cd"));
    let editor = focus_editor(&mut core, 5);
    let out = walk(core.tree_mut(), mark(editor, 3, 5));
    let lines = underlines(&out);
    assert_eq!(lines.len(), 1);
    let caret = painted_carets(&out)[0];
    assert_eq!(out.caret_rect, Some(caret));
    assert!((lines[0].width_end() - caret.origin.x).abs() < 0.01);
}

#[test]
fn a_password_masks_its_composing_text_and_measures_the_mask() {
    let value = "é日本";
    let mut core = Mikui::new().child(TextField::new(value).kind(TextFieldKind::Password));
    let editor = focus_editor(&mut core, value.len());
    let out = walk(core.tree_mut(), mark(editor, "é".len(), value.len()));
    let mut plain = Mikui::new().child(TextField::new("•••"));
    let other = focus_editor(&mut plain, "•••".len());
    let expected = walk(plain.tree_mut(), mark(other, "•".len(), "•••".len()));
    assert_eq!(underlines(&out), underlines(&expected));
    assert_eq!(underlines(&out).len(), 1);
    assert_eq!(out.caret_rect, expected.caret_rect);
    assert!(out.scene.primitives.iter().all(|p| !matches!(
        p,
        Primitive::Text(t) if t.content.contains('日') || t.content.contains('é')
    )));
}

#[test]
fn no_mark_a_stale_mark_and_another_editors_mark_change_nothing() {
    let mut core = Mikui::new()
        .child(TextField::new("ab"))
        .child(Textarea::new("cd"));
    let editor = focus_editor(&mut core, 2);
    let other = core
        .tree()
        .nodes()
        .find(|node| matches!(node.kind, mikui_runtime::NodeKind::Custom { .. }))
        .unwrap()
        .id;
    let base = walk(core.tree_mut(), None);
    assert!(underlines(&base).is_empty());
    let elsewhere = walk(core.tree_mut(), mark(other, 0, 2));
    assert_eq!(base.scene.primitives, elsewhere.scene.primitives);
    // Past the end of the text: clamped, not a panic.
    let stale = walk(core.tree_mut(), mark(editor, 9, 20));
    assert_eq!(underlines(&stale).len(), 1);
}

#[test]
fn the_caret_rect_stays_through_the_blink_off_phase() {
    for mut core in [
        Mikui::new().child(TextField::new("ab")),
        Mikui::new().child(Textarea::new("ab")),
    ] {
        focus_editor(&mut core, 1);
        let shown = walk(core.tree_mut(), None);
        let hidden = Walk {
            composing: None,
            offsets: &HashMap::new(),
            caret_visible: false,
        }
        .run(core.tree_mut());
        // Reduced motion keeps a text field's caret steady.
        assert!(shown.caret_rect.is_some());
        assert_eq!(hidden.caret_rect, shown.caret_rect);
    }
}

#[test]
fn an_unfocused_editor_has_no_caret_rect() {
    let mut core = Mikui::new()
        .child(TextField::new("ab"))
        .child(Textarea::new("cd"));
    assert_eq!(walk(core.tree_mut(), None).caret_rect, None);
}

#[test]
fn the_caret_rect_follows_a_scaled_parent() {
    for mut core in [
        Mikui::new().child(View::new().child(TextField::new("ab"))),
        Mikui::new().child(View::new().child(Textarea::new("ab"))),
    ] {
        focus_editor(&mut core, 1);
        let plain = walk(core.tree_mut(), None).caret_rect.unwrap();
        let parent = core.tree().get(core.tree().root()).unwrap().children[0];
        core.tree_mut().set_scale(parent, 0.5);
        let out = walk(core.tree_mut(), None);
        let scaled = out.caret_rect.unwrap();
        assert!((scaled.size.height - plain.size.height * 0.5).abs() < 0.01);
        assert_ne!(scaled.origin, plain.origin);
    }
}

#[test]
fn the_caret_rect_follows_a_scroll_area_and_leaves_with_the_editor() {
    for textarea in [false, true] {
        let area = ScrollArea::new().class("h-24 w-80");
        let area = if textarea {
            area.child(Textarea::new("ab").rows(1))
        } else {
            area.child(TextField::new("ab"))
        };
        let mut core = Mikui::new().child(area.child(View::new().class("h-96")));
        let editor = focus_editor(&mut core, 1);
        let area = core.tree().get(editor).unwrap().parent.unwrap();
        let at = |tree: &mut AppTree, offset: f32| {
            Walk {
                composing: None,
                offsets: &HashMap::from([(area, offset)]),
                caret_visible: true,
            }
            .run(tree)
        };
        let top = at(core.tree_mut(), 0.0).caret_rect.unwrap();
        let out = at(core.tree_mut(), 12.0);
        let moved = out.caret_rect.unwrap();
        assert!(moved.origin.y < top.origin.y);
        assert!(moved.height_end() <= painted_carets(&out)[0].height_end() + 0.01);
        assert_eq!(at(core.tree_mut(), 200.0).caret_rect, None);
    }
}

/// The rects of the selected pass of a text field's highlight.
fn highlights(out: &WalkOutput) -> Vec<Rect> {
    out.scene
        .primitives
        .iter()
        .filter_map(|p| match p {
            Primitive::PushSelectionPass(rect, SelectionPass::Selected) => Some(*rect),
            _ => None,
        })
        .collect()
}

#[test]
fn a_selected_clause_is_highlighted_inside_the_underline_masked_for_a_password() {
    let clause = |value: &str, kind: TextFieldKind| {
        let mut core = Mikui::new().child(TextField::new(value).kind(kind));
        let editor = focus_editor(&mut core, value.len());
        let first = value.chars().next().unwrap().len_utf8();
        let last = value.chars().last().unwrap().len_utf8();
        walk(
            core.tree_mut(),
            Some(Composing {
                node: editor,
                range: (first, value.len()),
                selection: Some((first, value.len() - last)),
                show_caret: true,
            }),
        )
    };
    let plain = clause("•••", TextFieldKind::Text);
    let (highlight, underline) = (highlights(&plain)[0], underlines(&plain)[0]);
    assert_eq!(highlight.origin.x, underline.origin.x);
    assert!(highlight.width_end() < underline.width_end());
    let password = clause("é日本", TextFieldKind::Password);
    assert_eq!(highlights(&password), highlights(&plain));
    assert_eq!(underlines(&password), underlines(&plain));
}

#[test]
fn the_caret_rect_follows_a_rotated_parent() {
    // Padded, so that the turned field stays inside the window.
    let mut core = Mikui::new().child(
        View::new()
            .class("p-32")
            .child(View::new().child(TextField::new("ab"))),
    );
    focus_editor(&mut core, 1);
    let plain = walk(core.tree_mut(), None).caret_rect.unwrap();
    let outer = core.tree().get(core.tree().root()).unwrap().children[0];
    let parent = core.tree().get(outer).unwrap().children[0];
    core.tree_mut()
        .set_rotation(parent, std::f32::consts::FRAC_PI_2);
    let turned = walk(core.tree_mut(), None).caret_rect.unwrap();
    // A quarter turn lays the upright bar on its side.
    assert!((turned.size.width - plain.size.height).abs() < 0.01);
    assert!((turned.size.height - plain.size.width).abs() < 0.01);
}

/// The bitmap font, with each run of Hebrew letters placed right to left as a
/// shaper places it. No test font has Hebrew glyphs.
struct Hebrew(BitmapTextSystem);

fn hebrew(c: char) -> bool {
    ('\u{5d0}'..='\u{5ea}').contains(&c)
}

impl TextSystem for Hebrew {
    fn resolve_font(&self, query: &FontQuery) -> Option<FontId> {
        self.0.resolve_font(query)
    }
    fn register_font_bytes(&self, bytes: Arc<[u8]>, index: u32) -> Result<FontId, TextError> {
        self.0.register_font_bytes(bytes, index)
    }
    fn layout(&self, text: &str, spec: &LayoutSpec, max_width_px: Option<f32>) -> Vec<LayoutRun> {
        let chars: Vec<char> = text.chars().collect();
        // This fake orders Hebrew itself, so the bitmap system must not.
        let written = LayoutSpec {
            base_direction: Default::default(),
            ..spec.clone()
        };
        let mut runs = self.0.layout(text, &written, max_width_px);
        for run in &mut runs {
            let is_hebrew = |cluster: u32| chars.get(cluster as usize).is_some_and(|&c| hebrew(c));
            for word in run
                .glyphs
                .chunk_by_mut(|a, b| is_hebrew(a.cluster) && is_hebrew(b.cluster))
            {
                let mut x = word[0].x_px;
                for glyph in word.iter_mut().rev() {
                    glyph.x_px = x;
                    x += glyph.x_advance_px;
                }
            }
        }
        runs
    }
    fn layout_with_clusters(
        &self,
        text: &str,
        spec: &LayoutSpec,
        max_width_px: Option<f32>,
    ) -> (Vec<LayoutRun>, Option<Arc<[TextCluster]>>) {
        let clusters = text.contains(hebrew).then(|| {
            text.char_indices()
                .map(|(at, c)| TextCluster {
                    bytes: at..at + c.len_utf8(),
                    level: u8::from(hebrew(c)),
                })
                .collect()
        });
        (self.layout(text, spec, max_width_px), clusters)
    }
    fn rasterize(&self, key: GlyphCacheKey) -> Result<GlyphImage, TextError> {
        self.0.rasterize(key)
    }
    fn families(&self) -> Vec<String> {
        self.0.families()
    }
}

/// The underlines of `range` as (left, width) in characters from the start of
/// the text.
fn spans(mut core: Mikui, value: &str, range: (usize, usize)) -> Vec<(f32, f32)> {
    let system = Hebrew(BitmapTextSystem::new());
    let editor = focus_editor(&mut core, value.len());
    let mut at = |range: (usize, usize)| {
        let out = Walk {
            composing: mark(editor, range.0, range.1),
            offsets: &HashMap::new(),
            caret_visible: true,
        }
        .run_with(core.tree_mut(), &system);
        underlines(&out)
    };
    let all = at((0, value.len()));
    assert_eq!(all.len(), 1);
    let width = all[0].size.width / value.chars().count() as f32;
    at(range)
        .iter()
        .map(|line| {
            (
                ((line.origin.x - all[0].origin.x) / width).round(),
                (line.size.width / width).round(),
            )
        })
        .collect()
}

#[test]
fn composing_right_to_left_and_mixed_text_is_underlined_where_it_shows() {
    let word = "\u{5d0}\u{5d1}\u{5d2}\u{5d3}";
    let mixed = "ab \u{5d0}\u{5d1}\u{5d2} cd";
    for textarea in [true, false] {
        let app = |value: &str| {
            if textarea {
                Mikui::new().child(Textarea::new(value))
            } else {
                Mikui::new().child(TextField::new(value))
            }
        };
        // The first two letters are the right half of the word.
        assert_eq!(spans(app(word), word, (0, 4)), [(2.0, 2.0)], "{textarea}");
        // "b ", then the first Hebrew letter, at the right of its word.
        assert_eq!(
            spans(app(mixed), mixed, (1, 5)),
            [(1.0, 2.0), (5.0, 1.0)],
            "{textarea}"
        );
    }
}

#[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
#[test]
fn a_combobox_shows_composing_japanese_of_a_font_of_the_system() {
    use mikui_core::components::Combobox;

    let (system, _) = crate::editor_line_tests::scripted();
    let mut core = Mikui::new().child(Combobox::new("Fruit").item("Apple"));
    let tree = core.tree_mut();
    let combobox = tree
        .nodes()
        .find(|node| {
            matches!(&node.kind, mikui_runtime::NodeKind::Custom { type_name, .. } if type_name == "combobox")
        })
        .map(|node| node.id)
        .expect("a combobox");
    // As a native window gives a Combobox its editor.
    tree.push_text_field(combobox, "", "", "", false, false, None)
        .expect("an editor");
    let editor = focus_editor(&mut core, 0);
    let mut carets = Vec::new();
    for text in ["に", "にほ", "日本"] {
        core.tree_mut()
            .set_text_field_state(editor, text, text.len(), None, "", false);
        let walk = Walk {
            composing: mark(editor, 0, text.len()),
            offsets: &HashMap::new(),
            caret_visible: true,
        };
        let out = walk.run_with(core.tree_mut(), &system);
        assert!(out.scene.primitives.iter().any(|primitive| matches!(
            primitive,
            Primitive::Text(painted) if painted.content == text
        )));
        let lines = underlines(&out);
        assert_eq!(lines.len(), 1, "{text}");
        let caret = out.caret_rect.expect("a caret");
        assert!(
            (lines[0].width_end() - caret.origin.x).abs() < 0.01,
            "{text}"
        );
        // One em, 14 pixels here, for each character of the system's font.
        let width = lines[0].size.width;
        assert!(
            width >= text.chars().count() as f32 * 13.0,
            "{text} {width}"
        );
        carets.push((caret.origin.y, caret.size.height));
    }
    assert!(
        carets.windows(2).all(|pair| pair[0] == pair[1]),
        "{carets:?}"
    );
}

#[test]
fn the_caret_line_stays_where_its_scroll_area_hides_it() {
    let area = ScrollArea::new()
        .class("h-24 w-80")
        .child(View::new().class("h-96"))
        .child(Textarea::new("ab"));
    let mut core = Mikui::new().child(area);
    let root = core.tree().get(core.tree().root()).unwrap().children[0];
    let editor = core.tree().get(root).unwrap().children[1];
    core.tree_mut().focus_text_field(editor);
    let out = walk(core.tree_mut(), None);
    assert_eq!(out.caret_rect, None);
    let line = out.caret_line.expect("a caret under the area");
    assert!(line.origin.y > 96.0, "{line:?}");
}
