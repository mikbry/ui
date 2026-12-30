//! Single-line fields in a right-to-left page: what is painted, where the
//! caret stands and what a click finds.

use std::collections::HashMap;
use std::sync::Arc;

use mikui_core::components::{InputGroup, InputGroupAlign, Mikui, TextField, View};
use mikui_runtime::{Direction, NodeId, NodeKind, TextFieldKind};
use mikui_text::bidi::BaseDirection;
use mikui_text::{CompositeTextSystem, FontId, LayoutSpec, TextSystem};

use super::{
    walk_app_tree_cached_with_capabilities, FieldPaint, WalkCache, WalkOptions, WalkOutput,
};
use crate::components::word_range_at;
use crate::theme::WgpuTheme;
use crate::types::{Primitive, Rect, Size, Text};
use crate::{
    text_field_caret_hit, text_field_word_click_hit, BlendSpace, Scene, WgpuRendererRegistry,
};

const LATO: &[u8] = include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf");
/// Narrow enough for [`LONG`] not to fit.
const WIDTH: f32 = 240.0;
const LONG: &str = "sk-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-END";
const HEBREW: &str = "שלום עולם";

struct Field {
    system: CompositeTextSystem,
    font: FontId,
    core: Mikui,
    id: NodeId,
}

struct Painted {
    out: WalkOutput,
    paint: FieldPaint,
    scene: Scene,
}

impl Field {
    fn of(direction: Direction, field: TextField) -> Self {
        Self::within(Mikui::new().child(View::new().direction(direction).child(field)))
    }

    fn rtl(value: &str) -> Self {
        Self::of(Direction::Rtl, TextField::new(value))
    }

    fn within(core: Mikui) -> Self {
        let mut system = CompositeTextSystem::new();
        let font = system.register_sfnt_face(Arc::from(LATO), 0).unwrap();
        let id = core
            .tree()
            .nodes()
            .find(|n| matches!(n.kind, NodeKind::TextField(_)))
            .unwrap()
            .id;
        Self {
            system,
            font,
            core,
            id,
        }
    }

    fn walk(&mut self) -> Painted {
        let registry = WgpuRendererRegistry::with_defaults();
        let offsets = HashMap::new();
        let options = WalkOptions {
            viewport: Size::new(WIDTH, 400.0),
            theme: WgpuTheme::default(),
            text_system: &self.system,
            slug_font_id: Some(self.font),
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        registry.debug_record_field_paint();
        let (out, _) = walk_app_tree_cached_with_capabilities(
            self.core.tree(),
            &registry,
            &options,
            &mut WalkCache::default(),
            true,
        )
        .unwrap();
        let paint = registry
            .debug_take_field_paint()
            .into_iter()
            .find(|(id, _)| *id == self.id)
            .unwrap()
            .1;
        let scene = out.scene.clone();
        Painted { out, paint, scene }
    }

    /// Paints with the focus and this caret and anchor.
    fn at(&mut self, caret: usize, anchor: Option<usize>) -> Painted {
        let value = self.value();
        let tree = self.core.tree_mut();
        tree.focus_text_field(self.id);
        tree.set_text_field_value(self.id, &value, caret, anchor);
        self.walk()
    }

    fn value(&self) -> String {
        match &self.core.tree().get(self.id).unwrap().kind {
            NodeKind::TextField(f) => f.value.clone(),
            _ => unreachable!(),
        }
    }

    fn caret_x(&mut self, at: usize) -> f32 {
        self.at(at, None).paint.caret_rect.unwrap().origin.x
    }

    fn hit(&self, painted: &Painted, x: f32, word: bool) -> usize {
        let hit = if word {
            text_field_word_click_hit
        } else {
            text_field_caret_hit
        };
        hit(
            self.core.tree(),
            &painted.out.hit_tests,
            &self.system,
            self.font,
            &WgpuTheme::default(),
            WIDTH,
            Some(self.id),
            x,
        )
        .unwrap()
        .2
    }

    /// The painted characters of `text`, left to right, each with its left and
    /// right.
    fn glyphs(&self, text: &Text) -> Vec<(char, f32, f32)> {
        let spec = LayoutSpec {
            base_direction: text.style.base_direction,
            font_id: self.font,
            font_generation: 0,
            font_size_px: text.style.font_size_px,
            line_height_px: text.style.line_height_px,
            align: crate::tessellation::map_align(text.style.align),
            max_lines: Some(1),
            hinting: mikui_text::HintingMode::None,
            variations: mikui_text::VariationSettings::empty(),
            synthesis_flags: 0,
        };
        let chars: Vec<char> = text.content.chars().collect();
        let mut glyphs: Vec<_> = self
            .system
            .layout(&text.content, &spec, Some(text.rect.size.width))
            .iter()
            .flat_map(|run| {
                run.glyphs.iter().map(|glyph| {
                    let left = text.rect.origin.x + run.origin_x_px + glyph.x_px;
                    let shown = chars.get(glyph.cluster as usize).copied();
                    (shown.unwrap_or('…'), left, left + glyph.x_advance_px)
                })
            })
            .collect();
        glyphs.sort_by(|a, b| a.1.total_cmp(&b.1));
        glyphs
    }
}

fn texts(scene: &Scene) -> Vec<&Text> {
    scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Text(text) => Some(text),
            _ => None,
        })
        .collect()
}

fn order(glyphs: &[(char, f32, f32)]) -> String {
    glyphs.iter().map(|glyph| glyph.0).collect()
}

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.05, "{a} != {b}");
}

fn ends(rect: Rect) -> (f32, f32) {
    (rect.origin.x, rect.width_end())
}

/// Every boundary of `value`, in bytes.
fn boundaries(value: &str) -> impl Iterator<Item = usize> + '_ {
    value.char_indices().map(|(at, _)| at).chain([value.len()])
}

/// The text is painted at the right edge in `shown` order, the caret stands at
/// its two ends and every caret position is found again by a click.
fn check_right_to_left(mut field: Field, shown: &str) {
    let value = field.value();
    let painted = field.at(value.len(), None);
    assert_eq!(painted.paint.text.base_direction, BaseDirection::Rtl);
    let text = *texts(&painted.scene).last().unwrap();
    let glyphs = field.glyphs(text);
    assert_eq!(order(&glyphs), shown);
    let (_, right) = ends(painted.paint.text_rect);
    near(glyphs.last().unwrap().2, right);
    near(field.caret_x(0), right);
    near(field.caret_x(value.len()), glyphs[0].1);
    for at in boundaries(&value) {
        let x = field.caret_x(at);
        let painted = field.at(at, None);
        // Where directions meet, two positions can share one x.
        let found = field.hit(&painted, x, false);
        near(field.caret_x(found), x);
    }
}

#[test]
fn a_right_to_left_field_paints_its_line_at_the_right_in_the_paragraphs_order() {
    for (value, shown) in [
        ("sk-...", "...-sk"),
        ("+33 12", "12 33+"),
        ("שלום", "םולש"),
        ("ab ", " ab"),
    ] {
        check_right_to_left(Field::rtl(value), shown);
    }
}

#[test]
fn a_password_paints_its_bullets_at_the_right() {
    let mut field = Field::of(
        Direction::Rtl,
        TextField::new("abc").kind(TextFieldKind::Password),
    );
    let painted = field.at(3, None);
    let text = *texts(&painted.scene).last().unwrap();
    let glyphs = field.glyphs(text);
    let (_, right) = ends(painted.paint.text_rect);
    assert_eq!(order(&glyphs), "•••");
    near(glyphs[2].2, right);
    near(field.caret_x(0), right);
    near(field.caret_x(3), glyphs[0].1);
    let painted = field.at(3, None);
    assert_eq!(field.hit(&painted, glyphs[1].1, false), 2);
}

#[test]
fn an_empty_field_has_its_caret_and_placeholder_at_the_right() {
    let mut field = Field::of(Direction::Rtl, TextField::new("").placeholder("sk-..."));
    let painted = field.at(0, None);
    let (_, right) = ends(painted.paint.text_rect);
    near(painted.paint.caret_rect.unwrap().origin.x, right);
    let text = *texts(&painted.scene).last().unwrap();
    let glyphs = field.glyphs(text);
    assert_eq!(order(&glyphs), "...-sk");
    near(glyphs.last().unwrap().2, right);
    assert_eq!(field.hit(&painted, right - 40.0, false), 0);
}

#[test]
fn a_selection_and_a_double_click_take_the_right_characters() {
    let mut field = Field::rtl(HEBREW);
    let two = "של".len();
    let (from, to) = (field.caret_x(two), field.caret_x(0));
    let painted = field.at(two, Some(0));
    let selected: Vec<Rect> = painted
        .scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::PushSelectionPass(rect, crate::types::SelectionPass::Selected) => {
                Some(*rect)
            }
            _ => None,
        })
        .collect();
    assert_eq!(selected.len(), 1);
    near(selected[0].origin.x, from);
    near(selected[0].width_end(), to);

    let space = "שלום".len();
    for (at, word) in [(space - 2, "שלום"), (space + 3, "עולם")] {
        let next = at + HEBREW[at..].chars().next().unwrap().len_utf8();
        let middle = (field.caret_x(at) + field.caret_x(next)) / 2.0;
        let painted = field.at(0, None);
        let (start, end) = word_range_at(HEBREW, field.hit(&painted, middle, true));
        assert_eq!(&HEBREW[start..end], word);
    }
}

#[test]
fn a_long_value_runs_out_of_the_left_side() {
    let mut field = Field::rtl(LONG);
    let painted = field.at(LONG.len(), None);
    let (left, right) = ends(painted.paint.text_rect);
    near(painted.paint.caret_rect.unwrap().origin.x, left);
    let text = *texts(&painted.scene).last().unwrap();
    let glyphs = field.glyphs(text);
    // The whole line, clipped, not cut short with an ellipsis.
    assert_eq!(order(&glyphs), LONG);
    near(glyphs.last().unwrap().2, right);
    assert!(glyphs[0].1 < left);
    assert!(painted.scene.primitives.iter().any(|primitive| matches!(
        primitive,
        Primitive::PushClip(clip) if ends(*clip) == (left, right)
    )));
    near(field.caret_x(0), right);
    // The last character, as far from the right edge as it is painted.
    let before_last = LONG.len() - 1;
    let painted = field.at(0, None);
    let d = glyphs.last().unwrap();
    assert_eq!(field.hit(&painted, d.1, false), before_last);
}

#[test]
fn a_telephone_number_and_a_left_to_right_page_stay_at_the_left() {
    for (direction, kind, value) in [
        (Direction::Rtl, TextFieldKind::Tel, "+33 12"),
        (Direction::Ltr, TextFieldKind::Text, "שלום 12"),
        (Direction::Ltr, TextFieldKind::Text, LONG),
    ] {
        let mut field = Field::of(direction, TextField::new(value).kind(kind));
        let painted = field.at(value.len(), None);
        assert_eq!(painted.paint.text.base_direction, BaseDirection::Ltr);
        let (left, right) = ends(painted.paint.text_rect);
        let text = *texts(&painted.scene).last().unwrap();
        assert_eq!(text.rect, painted.paint.text_rect);
        near(field.glyphs(text)[0].1, left);
        if value == LONG {
            near(painted.paint.caret_rect.unwrap().origin.x, right);
        } else {
            near(field.caret_x(0), left);
        }
    }
}

#[test]
fn a_field_in_a_group_is_right_to_left_and_a_file_field_is_left_alone() {
    let group =
        InputGroup::new(TextField::new("sk-...")).addon(InputGroupAlign::InlineStart, "https://");
    let grouped = Mikui::new().child(View::new().direction(Direction::Rtl).child(group));
    check_right_to_left(Field::within(grouped), "...-sk");

    let file = Field::of(Direction::Rtl, TextField::new("").kind(TextFieldKind::File));
    let node = file.core.tree().get(file.id).unwrap();
    let style = super::input_group::editor_style(
        file.core.tree(),
        node,
        WIDTH,
        WgpuTheme::default().input_for_viewport(true, WIDTH),
    );
    assert_eq!(style.text_style.base_direction, BaseDirection::Auto);
}

#[test]
fn a_content_sized_field_is_measured_in_the_direction_it_is_painted_in() {
    // Lato kerns "T." left to right; right to left the final full stop is in
    // another level than the letter.
    const KERNED: &str = "Rent T.";
    let width = |direction| {
        let row = View::new()
            .direction(direction)
            .class("flex items-center")
            .child(TextField::new(KERNED));
        let mut field = Field::within(Mikui::new().child(row));
        let painted = field.at(KERNED.len(), None);
        let text = *texts(&painted.scene).last().unwrap();
        let glyphs = field.glyphs(text);
        let line = glyphs.last().unwrap().2 - glyphs[0].1;
        let hit = painted.out.hit_tests.iter().find(|h| h.node == field.id);
        (hit.unwrap().rect.size.width, line)
    };
    let (ltr, rtl) = (width(Direction::Ltr), width(Direction::Rtl));
    assert!(rtl.1 > ltr.1 + 1.0, "no kerning to tell apart");
    near(rtl.0 - ltr.0, rtl.1 - ltr.1);
}

/// The path of a window with the system's fonts: text laid out in clusters,
/// which paint aligns by other code.
#[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
#[test]
fn hebrew_of_a_font_of_the_system_is_painted_where_the_caret_is() {
    let long = "שלום ".repeat(12);
    for value in ["שלום", "ab שלום", "שלום ", &long] {
        let mut field = Field::rtl(value);
        (field.system, field.font) = crate::editor_line_tests::scripted();
        let painted = field.at(value.len(), None);
        let (left, right) = ends(painted.paint.text_rect);
        let glyphs = field.glyphs(texts(&painted.scene).last().unwrap());
        let edge = glyphs.iter().map(|g| g.2).fold(f32::MIN, f32::max);
        near(edge, right);
        let starts = |x: f32| glyphs.iter().any(|g| (g.1 - x).abs() < 0.05);
        near(field.caret_x(0), right);
        if value == long {
            // Each character is painted: clipped, not cut with an ellipsis.
            assert_eq!(glyphs.len(), value.chars().count());
            assert!(glyphs[0].1 < left);
            near(painted.paint.caret_rect.unwrap().origin.x, left);
        } else {
            let last = value.trim_end().len();
            assert!(starts(field.caret_x(last)), "{value}");
        }
        for at in boundaries(value) {
            let x = field.caret_x(at);
            if x > left {
                let painted = field.at(at, None);
                let found = field.hit(&painted, x, false);
                near(field.caret_x(found), x);
            }
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn the_platforms_caret_follows_a_right_to_left_line_in_a_scaled_view() {
    let mut field = Field::rtl("sk-...");
    for at in [0, 3] {
        let painted = field.at(at, None);
        let caret = painted.paint.caret_rect.unwrap();
        let node = field.core.tree().get(field.id).unwrap();
        let style = super::input_group::editor_style(
            field.core.tree(),
            node,
            WIDTH,
            WgpuTheme::default().input_for_viewport(true, WIDTH),
        );
        let rect = painted.out.hit_tests.iter().find(|h| h.node == field.id);
        let edit = crate::text_edit::TextEditState::from_parts("sk-...", at, None);
        let platform = crate::appkit::text_caret(
            rect.unwrap().rect,
            &style,
            &field.system,
            field.font,
            &edit,
            2.0,
        );
        near(platform.position[0] as f32, caret.origin.x * 2.0);
    }
}
