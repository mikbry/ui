//! Single-line fields in a right-to-left page: what is painted, where the
//! caret stands and what a click finds.

use std::collections::HashMap;
use std::sync::Arc;

use mikui_core::components::{
    textarea, Button, ButtonGroup, ButtonGroupOrientation, InputGroup, InputGroupAlign, InputOtp,
    Mikui, TextField, Textarea, View,
};
use mikui_core::headless::{InputOtpPattern, TextareaEditState};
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
    text_field_caret_hit, text_field_word_click_hit, textarea_caret_hit_for_viewport, BlendSpace,
    Scene, WgpuRendererRegistry,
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
fn a_number_follows_the_page() {
    let field = TextField::new("-12").kind(TextFieldKind::Number);
    let mut field = Field::of(Direction::Rtl, field);
    let painted = field.at(3, None);
    assert_eq!(painted.paint.text.base_direction, BaseDirection::Rtl);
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
            rect.unwrap(),
            &style,
            &field.system,
            field.font,
            &edit,
            2.0,
            Some(1.0),
        );
        near(platform.position[0] as f32, caret.origin.x * 2.0);
        near(platform.position[1] as f32, caret.origin.y * 2.0);
    }
}

/// A group takes a border from a member that is not its first: the text moves
/// into that space, and a click and the platform's caret go with it.
#[test]
fn a_joined_field_finds_the_caret_where_its_text_is() {
    const VALUE: &str = "ab cd";
    let mut wrong = Vec::new();
    for orientation in [
        ButtonGroupOrientation::Horizontal,
        ButtonGroupOrientation::Vertical,
    ] {
        for direction in [Direction::Ltr, Direction::Rtl] {
            for first in [true, false] {
                let group = ButtonGroup::new().orientation(orientation);
                let input = TextField::new(VALUE);
                let group = if first {
                    View::new().child(group.input(input).child(Button::new("Go")))
                } else {
                    View::new().child(group.child(Button::new("Go")).input(input))
                };
                let mut field = Field::within(Mikui::new().child(group.direction(direction)));
                let case = format!("{orientation:?} {direction:?} first={first}");
                let mut check = |what: String, got: f32, expected: f32| {
                    if (got - expected).abs() >= 0.05 {
                        wrong.push(format!("{case}: {what}: {got} for {expected}"));
                    }
                };
                let painted = field.at(0, None);
                let text = *texts(&painted.scene)
                    .iter()
                    .find(|text| text.content == VALUE)
                    .unwrap();
                // Left to right in both directions, so glyph `i` is byte `i`.
                let glyphs = field.glyphs(text);
                let mut xs: Vec<(f32, usize)> = (0..=VALUE.len())
                    .map(|at| (field.caret_x(at), at))
                    .collect();
                xs.sort_by(|a, b| a.0.total_cmp(&b.0));
                check("left of the text".into(), glyphs[0].1, xs[0].0);
                check(
                    "right of the text".into(),
                    glyphs.last().unwrap().2,
                    xs.last().unwrap().0,
                );
                let painted = field.at(0, None);
                // Just each side of the middle, where the nearer caret changes.
                for pair in xs.windows(2).filter(|pair| pair[1].0 - pair[0].0 > 2.0) {
                    let middle = (pair[0].0 + pair[1].0) / 2.0;
                    for (x, expected) in [(middle - 0.4, pair[0].1), (middle + 0.4, pair[1].1)] {
                        let found = field.hit(&painted, x, false);
                        check(format!("click at {x}"), found as f32, expected as f32);
                    }
                }
                for (at, glyph) in glyphs.iter().enumerate() {
                    for x in [glyph.1 + 0.4, glyph.2 - 0.4] {
                        let found = field.hit(&painted, x, true);
                        check(format!("word click at {x}"), found as f32, at as f32);
                    }
                }
                for at in 0..=VALUE.len() {
                    let painted = field.at(at, None);
                    #[cfg(target_os = "macos")]
                    {
                        let node = field.core.tree().get(field.id).unwrap();
                        let style = super::input_group::editor_style(
                            field.core.tree(),
                            node,
                            WIDTH,
                            WgpuTheme::default().input_for_viewport(true, WIDTH),
                        );
                        let hit = painted.out.hit_tests.iter().find(|h| h.node == field.id);
                        let platform = crate::appkit::text_caret(
                            hit.unwrap(),
                            &style,
                            &field.system,
                            field.font,
                            &crate::text_edit::TextEditState::from_parts(VALUE, at, None),
                            1.0,
                            super::input_group::set_height_ratio(field.core.tree(), node, 1.0),
                        );
                        let caret = painted.paint.caret_rect.unwrap();
                        let [x, y] = platform.position.map(|v| v as f32);
                        check(format!("platform x {at}"), x, caret.origin.x);
                        check(format!("platform y {at}"), y, caret.origin.y);
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A right-to-left Textarea, driven as [`Field`] drives a single line.
struct Area(Field);

impl Area {
    fn within(core: Mikui) -> Self {
        let mut system = CompositeTextSystem::new();
        let font = system.register_sfnt_face(Arc::from(LATO), 0).unwrap();
        let id = core
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "textarea"))
            .unwrap()
            .id;
        Self(Field {
            system,
            font,
            core,
            id,
        })
    }

    fn of(direction: Direction, area: Textarea) -> Self {
        Self::within(Mikui::new().child(View::new().direction(direction).child(area)))
    }

    fn rtl(value: &str) -> Self {
        Self::of(Direction::Rtl, Textarea::new(value))
    }

    fn value(&self) -> String {
        match &self.0.core.tree().get(self.0.id).unwrap().kind {
            NodeKind::Custom { props, .. } => props["value"].as_str().unwrap().to_owned(),
            _ => unreachable!(),
        }
    }

    fn at(&mut self, caret: usize) -> Painted {
        let value = self.value();
        let id = self.0.id;
        let tree = self.0.core.tree_mut();
        tree.focus_text_field(id);
        textarea::edit(tree, id, |state| {
            *state = TextareaEditState::from_parts(value, caret, None)
        });
        self.0.walk()
    }

    fn caret(&mut self, at: usize) -> Rect {
        let caret = self.at(at).paint.caret_rect.unwrap();
        assert!(
            caret.size.width > 1.0,
            "the clip hides the caret: {caret:?}"
        );
        caret
    }

    fn hit(&self, painted: &Painted, x: f32, y: f32) -> usize {
        textarea_caret_hit_for_viewport(
            self.0.core.tree(),
            &painted.out.hit_tests,
            &self.0.system,
            self.0.font,
            &WgpuTheme::default(),
            Some(self.0.id),
            x,
            y,
            WIDTH,
        )
        .unwrap()
        .1
    }

    /// Every caret position is found again by a click where it shows.
    fn round_trip(&mut self) {
        let value = self.value();
        for at in boundaries(&value) {
            let caret = self.caret(at);
            let painted = self.at(at);
            // A click on the caret's left edge: a clamped caret stands a
            // little left of its position.
            let found = self.hit(&painted, caret.origin.x, caret.origin.y + 2.0);
            let again = self.caret(found);
            assert_eq!(again.origin.y, caret.origin.y, "{at} of {value:?}");
            near(again.origin.x, caret.origin.x);
        }
    }
}

/// The caret is 1.5px wide, and stays inside the box at its right edge.
const CARET: f32 = 1.5;

/// Each line stands at the right edge in `shown` order, with the caret at its
/// two ends.
fn check_area(mut area: Area, shown: &[&str]) {
    let value = area.value();
    let painted = area.at(value.len());
    assert_eq!(painted.paint.text.base_direction, BaseDirection::Rtl);
    let (_, right) = ends(painted.paint.text_rect);
    let lines: Vec<&Text> = texts(&painted.scene)
        .into_iter()
        .filter(|text| value.split('\n').any(|line| line == text.content))
        .collect();
    assert_eq!(lines.len(), shown.len());
    let mut start = 0;
    let mut above = None;
    for ((line, text), shown) in value.split('\n').zip(lines).zip(shown) {
        let glyphs = area.0.glyphs(text);
        assert_eq!(order(&glyphs), *shown);
        near(glyphs.last().unwrap().2, right);
        let first = area.caret(start);
        near(first.origin.x, right - CARET);
        near(area.caret(start + line.len()).origin.x, glyphs[0].1);
        assert!(above.is_none_or(|above| first.origin.y > above));
        above = Some(first.origin.y);
        start += line.len() + 1;
    }
    area.round_trip();
}

const TWO: &str = "sk-...\nשלום";

#[test]
fn a_right_to_left_textarea_paints_each_line_at_the_right() {
    check_area(Area::rtl(TWO), &["...-sk", "םולש"]);
    check_area(Area::rtl("+33 12\nab "), &["12 33+", " ab"]);
}

#[test]
fn a_textarea_in_a_group_is_right_to_left() {
    let group = InputGroup::textarea(Textarea::new(TWO));
    let core = Mikui::new().child(View::new().direction(Direction::Rtl).child(group));
    check_area(Area::within(core), &["...-sk", "םולש"]);
}

#[test]
fn an_empty_textarea_has_its_caret_and_placeholder_at_the_right() {
    for placeholder in ["Type here.", HEBREW] {
        let mut area = Area::of(Direction::Rtl, Textarea::new("").placeholder(placeholder));
        let painted = area.at(0);
        let (_, right) = ends(painted.paint.text_rect);
        near(area.caret(0).origin.x, right - CARET);
        let glyphs = area.0.glyphs(texts(&painted.scene).last().unwrap());
        near(glyphs.last().unwrap().2, right);
        assert_eq!(
            area.hit(&painted, right - 40.0, painted.paint.text_rect.origin.y),
            0
        );
    }
}

#[test]
fn up_and_down_keep_the_column_of_a_right_to_left_textarea() {
    let value = "שלום עולם\nשלום עולם";
    let mut area = Area::rtl(value);
    let second = value.find('\n').unwrap() + 1;
    let column = "של".len();
    let from = area.caret(column);
    let mut state = TextareaEditState::from_parts(value, column, None);
    state.move_down(false);
    assert_eq!(state.caret(), second + column);
    let below = area.caret(state.caret());
    near(below.origin.x, from.origin.x);
    assert!(below.origin.y > from.origin.y);
    state.move_up(false);
    assert_eq!(state.caret(), column);
}

#[test]
fn clicks_on_two_lines_select_across_them() {
    let mut area = Area::rtl(TWO);
    let (from, to) = (area.caret(3), area.caret(TWO.len()));
    let painted = area.at(0);
    let anchor = area.hit(&painted, from.origin.x, from.origin.y + 2.0);
    let caret = area.hit(&painted, to.origin.x, to.origin.y + 2.0);
    assert_eq!((anchor, caret), (3, TWO.len()));
    let state = TextareaEditState::from_parts(TWO, caret, Some(anchor));
    let (from, to) = state.selection().unwrap();
    assert_eq!(&TWO[from..to], "...\nשלום");
}

#[test]
fn a_long_line_of_a_textarea_runs_out_of_the_left_side() {
    let value = format!("ab\n{LONG}");
    let mut area = Area::rtl(&value);
    let painted = area.at(value.len());
    let (left, right) = ends(painted.paint.text_rect);
    near(area.caret(value.len()).origin.x, left);
    // The box scrolled: every line moved right by as much.
    let painted = area.at(value.len());
    let lines = texts(&painted.scene);
    let long = area.0.glyphs(lines.last().unwrap());
    assert_eq!(order(&long), LONG);
    near(long[0].1, left);
    assert!(long.last().unwrap().2 > right);
    assert!(area.0.glyphs(lines[lines.len() - 2])[0].1 > right - 40.0);
    // At the start of the long line the box is not scrolled.
    near(area.caret(3).origin.x, right - CARET);
    for at in [3, value.len() - 1, value.len()] {
        let caret = area.caret(at);
        let painted = area.at(at);
        assert_eq!(area.hit(&painted, caret.origin.x, caret.origin.y + 2.0), at);
    }
}

#[test]
fn a_textarea_underlines_its_composing_text_from_the_right() {
    let mut area = Area::rtl(HEBREW);
    let (end, start) = (area.caret(0), area.caret("שלום".len()));
    let painted = area.at(0);
    let mut scene = Scene::new(Size::new(WIDTH, 400.0));
    let tree = area.0.core.tree();
    let style = super::input_group::area_style(
        tree,
        tree.get(area.0.id).unwrap(),
        &WgpuTheme::default(),
        WIDTH,
        WgpuTheme::default().input(true),
    );
    crate::components::textarea_composing(
        &mut scene,
        painted.out.hit_tests[0].rect,
        HEBREW,
        None,
        style.text_style.line_height_px,
        &style,
        &area.0.system,
        area.0.font,
        Some((0, "שלום".len())),
        true,
    );
    let underlines: Vec<Rect> = scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Quad(quad) if quad.rect.size.height == 1.0 => Some(quad.rect),
            _ => None,
        })
        .collect();
    let left = underlines
        .iter()
        .map(|r| r.origin.x)
        .fold(f32::MAX, f32::min);
    let right = underlines
        .iter()
        .map(|r| r.width_end())
        .fold(f32::MIN, f32::max);
    let text = *texts(&scene).last().unwrap();
    let glyphs = area.0.glyphs(text);
    near(right, glyphs.last().unwrap().2);
    near(left, start.origin.x);
    near(
        underlines.iter().map(|r| r.size.width).sum(),
        end.origin.x + CARET - start.origin.x,
    );
}

#[test]
fn a_left_to_right_page_keeps_a_textarea_left_to_right() {
    let mut area = Area::of(Direction::Ltr, Textarea::new("שלום 12"));
    let painted = area.at(0);
    assert_eq!(painted.paint.text.base_direction, BaseDirection::Ltr);
    let (left, _) = ends(painted.paint.text_rect);
    near(
        area.0.glyphs(texts(&painted.scene).last().unwrap())[0].1,
        left,
    );
}

#[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
#[test]
fn a_textarea_of_a_font_of_the_system_has_its_caret_where_the_text_is() {
    let long = "שלום ".repeat(12);
    let value = format!("ab שלום\n{long}");
    let mut area = Area::rtl(&value);
    (area.0.system, area.0.font) = crate::editor_line_tests::scripted();
    let painted = area.at("ab שלום".len());
    let (_, right) = ends(painted.paint.text_rect);
    let first = texts(&painted.scene)
        .into_iter()
        .find(|text| text.content == "ab שלום")
        .unwrap();
    let glyphs = area.0.glyphs(first);
    near(glyphs.iter().map(|g| g.2).fold(f32::MIN, f32::max), right);
    near(area.caret(0).origin.x, right - CARET);
    let left = painted.paint.text_rect.origin.x;
    near(area.caret(value.len()).origin.x, left);
    area.round_trip();
}

/// The painted texts of one character, with the left of their box.
fn characters(core: &Mikui) -> Vec<(String, f32, BaseDirection)> {
    let system = CompositeTextSystem::new();
    let registry = WgpuRendererRegistry::with_defaults();
    let offsets = HashMap::new();
    let options = WalkOptions {
        viewport: Size::new(400.0, 400.0),
        theme: WgpuTheme::default(),
        text_system: &system,
        slug_font_id: None,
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
    let (out, _) = walk_app_tree_cached_with_capabilities(
        core.tree(),
        &registry,
        &options,
        &mut WalkCache::default(),
        true,
    )
    .unwrap();
    let mut found: Vec<_> = texts(&out.scene)
        .into_iter()
        .filter(|text| text.content.chars().count() == 1)
        .map(|text| {
            let base = text.style.base_direction;
            (text.content.clone(), text.rect.origin.x, base)
        })
        .collect();
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    found
}

fn code(direction: Direction, otp: InputOtp) -> Mikui {
    Mikui::new().child(View::new().direction(direction).child(otp))
}

#[test]
fn a_right_to_left_code_starts_in_the_slot_at_the_right() {
    for (direction, shown, base) in [
        (Direction::Rtl, ["(", "2", "1"], BaseDirection::Rtl),
        (Direction::Ltr, ["1", "2", "("], BaseDirection::Ltr),
    ] {
        let slots = InputOtp::new(3)
            .pattern(InputOtpPattern::Any)
            .display_slots()
            .value("12(");
        let painted = characters(&code(direction, slots));
        let order: Vec<&str> = painted.iter().map(|p| p.0.as_str()).collect();
        assert_eq!(order, shown);
        // A bracket is mirrored in a right-to-left slot, as in the page.
        assert!(painted.iter().all(|p| p.2 == base), "{painted:?}");

        let plain = characters(&code(direction, InputOtp::new(3).value("123")));
        let order: Vec<&str> = plain.iter().map(|p| p.0.as_str()).collect();
        let shown = if base == BaseDirection::Rtl {
            ["3", "2", "1"]
        } else {
            ["1", "2", "3"]
        };
        assert_eq!(order, shown, "the painter of its own");
    }
}
