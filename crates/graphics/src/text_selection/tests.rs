use std::sync::Arc;

use mikui_text::{
    BitmapTextSystem, CompositeTextSystem, FontId, LayoutRun, LayoutSpec, TextAlign, TextSystem,
};
use unicode_segmentation::UnicodeSegmentation;

use super::*;

const LATO: &[u8] = include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf");
const AMIRI: &[u8] = include_bytes!("../../../text/tests/fixtures/amiri/Amiri-Regular.ttf");
const LINE: f32 = 20.0;

struct Provider {
    name: &'static str,
    system: Box<dyn TextSystem>,
    font: FontId,
}

fn sfnt() -> Provider {
    let mut system = CompositeTextSystem::new();
    let font = system.register_sfnt_face(Arc::from(LATO), 0).unwrap();
    let arabic = system.register_sfnt_face(Arc::from(AMIRI), 0).unwrap();
    system.set_fallback_chain(font, &[arabic]).unwrap();
    Provider {
        name: "sfnt",
        system: Box::new(system),
        font,
    }
}

fn providers() -> [Provider; 2] {
    let bitmap = Provider {
        name: "bitmap",
        system: Box::new(BitmapTextSystem::new()),
        font: FontId::BITMAP,
    };
    [bitmap, sfnt()]
}

#[derive(Debug, Clone, Copy)]
struct Case {
    source: &'static str,
    width: Option<f32>,
    max_lines: Option<usize>,
    align: TextAlign,
}

const fn case(source: &'static str, width: Option<f32>) -> Case {
    Case {
        source,
        width,
        max_lines: None,
        align: TextAlign::Start,
    }
}

const CASES: &[Case] = &[
    case("one line", None),
    case("wrapped onto several lines of text", Some(60.0)),
    case("averyveryverylongword", Some(40.0)),
    case("   leading spaces", Some(200.0)),
    case("spaces    at    the    wraps", Some(50.0)),
    Case {
        max_lines: Some(1),
        ..case("cut by an ellipsis here", Some(80.0))
    },
    Case {
        max_lines: Some(2),
        ..case("cut by an ellipsis on line two", Some(60.0))
    },
    Case {
        align: TextAlign::Center,
        ..case("centred lines of text", Some(90.0))
    },
    Case {
        align: TextAlign::End,
        ..case("lines at the end edge", Some(90.0))
    },
    case("é à ç 日本語 €5", Some(60.0)),
    case("e\u{301}te\u{301} and a\u{300}\u{301}", Some(200.0)),
    case("e\u{301}e\u{301}e\u{301}e\u{301}", Some(20.0)),
    case("ab سل cd 😀 ef", Some(200.0)),
    case("first\n\n  third\n", Some(100.0)),
    case("\n\nafter blank lines", Some(200.0)),
    case("a\r\nb", Some(200.0)),
    case("", Some(100.0)),
    case("     ", Some(100.0)),
    case("\n", None),
];

fn layout(provider: &Provider, case: Case, line_height: f32) -> Vec<LayoutRun> {
    let spec = LayoutSpec {
        font_id: provider.font,
        font_size_px: 14.0,
        line_height_px: line_height,
        align: case.align,
        max_lines: case.max_lines,
        ..LayoutSpec::default()
    };
    provider.system.layout(case.source, &spec, case.width)
}

/// The box of each grapheme on each line, read from the glyphs alone.
fn boxes(source: &str, runs: &[LayoutRun]) -> Vec<(usize, Range<usize>, f32, f32)> {
    let graphemes: Vec<Range<usize>> = boundaries(source)
        .windows(2)
        .map(|pair| pair[0]..pair[1])
        .collect();
    let mut out: Vec<(usize, Range<usize>, f32, f32)> = Vec::new();
    let mut baselines: Vec<f32> = Vec::new();
    for run in runs {
        if baselines.last() != Some(&run.line_y_baseline_px) {
            baselines.push(run.line_y_baseline_px);
        }
        let line = baselines.len() - 1;
        for glyph in &run.glyphs {
            let Some((at, _)) = source.char_indices().nth(glyph.cluster as usize) else {
                continue;
            };
            if glyph.x_advance_px <= 0.0 {
                continue;
            }
            let bytes = graphemes.iter().find(|g| g.contains(&at)).unwrap().clone();
            let left = run.origin_x_px + glyph.x_px;
            let right = left + glyph.x_advance_px;
            match out.last_mut().filter(|b| b.0 == line && b.1 == bytes) {
                Some(last) => {
                    last.2 = last.2.min(left);
                    last.3 = last.3.max(right);
                }
                None => out.push((line, bytes, left, right)),
            }
        }
    }
    out
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

fn middle(line: usize, line_height: f32) -> f32 {
    (line as f32 + 0.5) * line_height
}

/// Grapheme boundaries, and the one before each line break.
fn boundaries(source: &str) -> Vec<usize> {
    let mut ends: Vec<usize> = source
        .grapheme_indices(true)
        .map(|(at, _)| at)
        .chain(source.match_indices('\n').map(|(at, _)| at))
        .chain([source.len()])
        .collect();
    ends.sort_unstable();
    ends.dedup();
    ends
}

#[test]
fn the_point_at_a_glyph_edge_gives_its_offset_back() {
    for provider in providers() {
        for &case in CASES {
            for line_height in [LINE, 9.0] {
                let runs = layout(&provider, case, line_height);
                let text = TextLines::new(case.source, &runs, line_height);
                for (line, bytes, left, right) in boxes(case.source, &runs) {
                    let y = middle(line, line_height);
                    let name = (provider.name, case.source, &bytes);
                    assert_eq!(text.offset_at(Point::new(left, y)), bytes.start, "{name:?}");
                    assert_eq!(text.offset_at(Point::new(right, y)), bytes.end, "{name:?}");
                }
            }
        }
    }
}

#[test]
fn a_highlight_covers_exactly_the_boxes_of_its_glyphs() {
    for provider in providers() {
        for &case in CASES {
            let runs = layout(&provider, case, LINE);
            let text = TextLines::new(case.source, &runs, LINE);
            let boxes = boxes(case.source, &runs);
            let ends = boundaries(case.source);
            for (i, &a) in ends.iter().enumerate() {
                for &b in &ends[i..] {
                    let mut expected: Vec<(usize, f32, f32)> = Vec::new();
                    for (line, _, left, right) in boxes
                        .iter()
                        .filter(|(_, bytes, ..)| bytes.start >= a && bytes.end <= b)
                    {
                        match expected.last_mut().filter(|e| e.0 == *line) {
                            Some(e) => {
                                e.1 = e.1.min(*left);
                                e.2 = e.2.max(*right);
                            }
                            None => expected.push((*line, *left, *right)),
                        }
                    }
                    // An ellipsis stands for what follows the kept text.
                    let count = case.source.chars().count() as u32;
                    let dots = runs
                        .iter()
                        .flat_map(|run| run.glyphs.iter().map(move |g| (run, g)))
                        .filter(|(_, g)| g.cluster >= count)
                        .map(|(run, g)| (run.origin_x_px + g.x_px, g.x_advance_px));
                    let kept = boxes.iter().map(|(_, bytes, ..)| bytes.end).max();
                    for (x, width) in dots {
                        let kept = kept.unwrap_or(0);
                        if a < case.source.len() && b > kept && a != b {
                            let line = boxes.iter().map(|b| b.0).max().unwrap_or(0);
                            match expected
                                .last_mut()
                                .filter(|e| e.0 == line && e.2 >= x - 0.5)
                            {
                                Some(e) => e.2 = e.2.max(x + width),
                                None => expected.push((line, x, x + width)),
                            }
                        }
                    }
                    let got = text.highlight(a..b);
                    let name = (provider.name, case.source, a, b);
                    assert_eq!(got.len(), expected.len(), "{name:?} {got:?}");
                    for (rect, (line, left, right)) in got.iter().zip(expected) {
                        assert!(near(rect.origin.x, left), "{name:?}");
                        assert!(near(rect.origin.x + rect.size.width, right), "{name:?}");
                        assert!(near(rect.origin.y, line as f32 * LINE), "{name:?}");
                        assert!(near(rect.size.height, LINE), "{name:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn any_point_gives_a_grapheme_boundary() {
    let coordinates = [
        f32::NAN,
        f32::NEG_INFINITY,
        f32::INFINITY,
        f32::MIN,
        f32::MAX,
        -5.0,
        0.0,
        3.0,
        17.0,
        31.0,
        44.0,
        70.0,
    ];
    for provider in providers() {
        for &case in CASES {
            let runs = layout(&provider, case, LINE);
            let text = TextLines::new(case.source, &runs, LINE);
            let ends = boundaries(case.source);
            for x in coordinates {
                for y in coordinates {
                    let offset = text.offset_at(Point::new(x, y));
                    assert!(ends.contains(&offset), "{} {case:?} {x} {y}", provider.name);
                }
            }
            assert_eq!(text.offset_at(Point::new(30.0, -1.0)), 0);
            assert_eq!(text.offset_at(Point::new(0.0, 1.0e6)), case.source.len());
        }
    }
}

#[test]
fn characters_without_a_glyph_belong_to_the_nearest_edge() {
    for provider in providers() {
        let name = provider.name;
        let lines = |source, width, max_lines| {
            let case = Case {
                max_lines,
                ..case(source, width)
            };
            TextLines::new(source, &layout(&provider, case, LINE), LINE)
        };
        let at = |text: &TextLines, x: f32, line: usize| {
            text.offset_at(Point::new(x, middle(line, LINE)))
        };

        let leading = lines("  ab", Some(100.0), None);
        assert_eq!(at(&leading, -10.0, 0), 2, "{name}");
        assert!(leading.highlight(0..2).is_empty(), "{name}");

        // The space the wrap drops is between the two line edges.
        let wrapped = lines("hello world", Some(45.0), None);
        assert_eq!(at(&wrapped, 500.0, 0), 5, "{name}");
        assert_eq!(at(&wrapped, -10.0, 1), 6, "{name}");
        assert!(wrapped.highlight(5..6).is_empty(), "{name}");

        let blank = lines("ab\n\ncd", None, None);
        assert_eq!(at(&blank, 500.0, 0), 2, "{name}");
        assert_eq!(at(&blank, 50.0, 1), 3, "{name}");
        assert_eq!(at(&blank, -10.0, 2), 4, "{name}");
        assert_eq!(blank.highlight(0..6).len(), 2, "{name}");

        let trailing = lines("ab\n", None, None);
        assert_eq!(at(&trailing, 0.0, 1), 3, "{name}");

        let first = lines("\nab", None, None);
        assert_eq!(at(&first, 500.0, 0), 0, "{name}");
        assert_eq!(at(&first, -10.0, 1), 1, "{name}");

        for source in ["", "   "] {
            let text = lines(source, Some(100.0), None);
            assert_eq!(at(&text, 500.0, 0), 0, "{name}");
            assert!(text.highlight(0..source.len()).is_empty(), "{name}");
        }
    }
}

#[test]
fn an_ellipsis_stands_where_the_kept_text_ends() {
    for provider in providers() {
        let name = provider.name;
        let case = Case {
            max_lines: Some(1),
            ..case("abc defghijklmnop", Some(70.0))
        };
        let runs = layout(&provider, case, LINE);
        let text = TextLines::new(case.source, &runs, LINE);
        let kept = boxes(case.source, &runs);
        let (end, right) = kept.last().map(|b| (b.1.end, b.3)).unwrap();
        assert!(end < case.source.len(), "{name}");
        let dots = Point::new(right + 3.0, middle(0, LINE));
        assert_eq!(text.offset_at(dots), end, "{name}");
        // A range that reaches into the hidden text takes the dots with it.
        let all = text.highlight(0..case.source.len());
        assert_eq!(all.len(), 1, "{name}");
        assert!(all[0].width_end() > right + 1.0, "{name}");
        let kept_only = text.highlight(0..end);
        assert!(near(kept_only[0].width_end(), right), "{name}");
        // And so does a range inside it.
        let hidden = text.highlight(end + 2..end + 4);
        assert_eq!(hidden.len(), 1, "{name}");
        assert!(near(hidden[0].origin.x, right), "{name}");
    }
}

/// Too narrow for any character beside the dots.
#[test]
fn a_line_of_dots_only_follows_the_text_above_it() {
    for (source, max_lines, line, offset) in [
        ("abcdef", 1, 0, 0),
        ("ab cd ef", 2, 1, 2),
        ("ab\ncd\nef", 2, 1, 3),
    ] {
        let case = Case {
            max_lines: Some(max_lines),
            ..case(source, Some(18.0))
        };
        let [bitmap, _] = providers();
        let runs = layout(&bitmap, case, LINE);
        let text = TextLines::new(source, &runs, LINE);
        let point = Point::new(2.0, middle(line, LINE));
        assert_eq!(text.offset_at(point), offset, "{source:?}");
    }
}

#[test]
fn faces_on_one_line_share_one_highlight() {
    let provider = sfnt();
    for source in ["ab سل cd", "ab 😀 cd"] {
        let runs = layout(&provider, case(source, None), LINE);
        assert!(runs.len() > 1, "{source:?}");
        let text = TextLines::new(source, &runs, LINE);
        let rects = text.highlight(0..source.len());
        assert_eq!(rects.len(), 1, "{source:?} {rects:?}");
        assert_eq!(rects[0].size.height, LINE);
    }
}

#[test]
fn a_range_that_takes_part_of_a_cluster_takes_all_of_it() {
    let source = "e\u{301}x\ny";
    let [bitmap, _] = providers();
    let runs = layout(&bitmap, case(source, None), LINE);
    let text = TextLines::new(source, &runs, LINE);
    assert!(text.contains(0, &(0..1)));
    assert!(text.contains(1, &(0..1)));
    assert!(!text.contains(2, &(0..1)));
    assert!(!text.contains(0, &(1..1)));
    // Past the source: an ellipsis.
    assert!(!text.contains(99, &(0..source.len())));
    assert_eq!(text.highlight(0..1), text.highlight(0..3));
}

#[cfg(feature = "opentype-shaping")]
mod bidi {
    use mikui_text::bidi::{BaseDirection, BidiInfo, CaretLine};
    use mikui_text::shaping::opentype::bidi::ParagraphDirection;
    use mikui_text::shaping::opentype::{layout_bidi_line, plan_wrapped_bidi_text};

    use super::*;

    fn system() -> (CompositeTextSystem, FontId) {
        let mut system = CompositeTextSystem::new();
        let font = system.register_sfnt_face(Arc::from(AMIRI), 0).unwrap();
        (system, font)
    }

    #[test]
    fn offsets_and_highlights_agree_with_the_caret_model() {
        let (system, font) = system();
        let sources = [
            "abc سلام def",
            "سلام abc 12 عالم",
            "éffi (سَلَام) 12 z",
            "س(ب) 12 z",
            "abc سلام",
            "سلام abc",
            "a\u{200f}b",
            "لا",
        ];
        let directions = [
            (ParagraphDirection::Auto, BaseDirection::Auto),
            (ParagraphDirection::Ltr, BaseDirection::Ltr),
            (ParagraphDirection::Rtl, BaseDirection::Rtl),
        ];
        for source in sources {
            for (direction, base) in directions {
                let spec = LayoutSpec {
                    font_size_px: 14.0,
                    line_height_px: LINE,
                    ..LayoutSpec::default()
                };
                let layout =
                    layout_bidi_line(&system, source, &spec, None, &[font], direction).unwrap();
                let clusters = bidi_clusters(&layout);
                let runs = &layout.measured().runs;
                let text = TextLines::with_clusters(source, runs, LINE, &clusters);

                let plan = layout.plan();
                let mut bounds: Vec<usize> = clusters.iter().map(|c| c.bytes.start).collect();
                bounds.push(source.len());
                let visible: Vec<bool> = plan
                    .clusters()
                    .iter()
                    .map(|c| !c.glyphs.is_empty())
                    .collect();
                let info = BidiInfo::new(source, base);
                let caret =
                    CaretLine::with_visibility(&info, 0..source.len(), &bounds, &visible).unwrap();
                let placed = plan.place_paragraph(0).unwrap();
                let mut edges: Vec<f32> = placed
                    .iter()
                    .filter(|c| visible[c.logical_index])
                    .map(|c| c.left_px)
                    .collect();
                edges.push(placed.last().unwrap().right_px);
                let name = (source, direction);
                assert_eq!(edges.len(), caret.slot_count(), "{name:?}");

                for (slot, &x) in edges.iter().enumerate() {
                    let expected = caret.offset_for_slot(slot).unwrap().0;
                    let got = text.offset_at(Point::new(x, middle(0, LINE)));
                    assert_eq!(got, expected, "{name:?} slot {slot}");
                }

                for (i, &a) in bounds.iter().enumerate() {
                    for &b in &bounds[i..] {
                        let expected: Vec<(f32, f32)> = caret
                            .selection(a..b)
                            .unwrap()
                            .iter()
                            .map(|s| (edges[s.slots.start], edges[s.slots.end]))
                            .collect();
                        let got = text.highlight(a..b);
                        assert_eq!(got.len(), expected.len(), "{name:?} {a}..{b}");
                        for (rect, (left, right)) in got.iter().zip(expected) {
                            assert!(near(rect.origin.x, left), "{name:?} {a}..{b}");
                            assert!(
                                near(rect.origin.x + rect.size.width, right),
                                "{name:?} {a}..{b}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_mixed_range_can_give_several_rectangles() {
        let (system, font) = system();
        let source = "abc سلام def";
        let spec = LayoutSpec {
            line_height_px: LINE,
            ..LayoutSpec::default()
        };
        let layout = layout_bidi_line(
            &system,
            source,
            &spec,
            None,
            &[font],
            ParagraphDirection::Auto,
        )
        .unwrap();
        let text = TextLines::with_clusters(
            source,
            &layout.measured().runs,
            LINE,
            &bidi_clusters(&layout),
        );
        // "c " and the first Arabic letter, which is at the right of its word.
        assert_eq!(text.highlight(2..6).len(), 2);
    }

    /// Wrapped right-to-left text with the clusters of its layout: a ligature,
    /// spaces at the wraps and left-to-right words on a wrapped line.
    #[test]
    fn wrapped_bidi_lines_keep_their_own_offsets() {
        let (mut system, font) = system();
        system.enable_bidi_labels();
        for source in [
            "سَلَام عالم سَلَام عالم سَلَام عالم",
            "عالم office def سلام عالم office def سلام عالم",
        ] {
            let spec = LayoutSpec {
                font_id: font,
                font_size_px: 14.0,
                line_height_px: LINE,
                ..LayoutSpec::default()
            };
            let width = Some(90.0);
            let (runs, clusters) = system.layout_with_clusters(source, &spec, width);
            assert_eq!(runs, system.layout(source, &spec, width));
            assert!(runs.len() > 1);
            let clusters: Vec<SourceCluster> = clusters
                .expect("shaped right to left")
                .iter()
                .map(|c| SourceCluster {
                    bytes: c.bytes.clone(),
                    level: c.level,
                })
                .collect();
            // A ligature stands for more than one character.
            assert!(clusters
                .iter()
                .any(|c| source[c.bytes.clone()].chars().count() > 1));
            let starts: Vec<usize> = source.char_indices().map(|(at, _)| at).collect();
            let text = TextLines::with_clusters(source, &runs, LINE, &clusters);
            let plan = plan_wrapped_bidi_text(
                &system,
                source,
                14.0,
                &[font],
                ParagraphDirection::Auto,
                90.0,
            )
            .unwrap();
            assert_eq!(plan.lines().len(), runs.len());
            for (index, (line, run)) in plan.lines().iter().zip(&runs).enumerate() {
                // The boxes of the clusters that show on this line.
                let mut boxes: Vec<(Range<usize>, f32, f32)> = Vec::new();
                for glyph in &run.glyphs {
                    let at = starts[glyph.cluster as usize];
                    let cluster = clusters.iter().find(|c| c.bytes.start == at).unwrap();
                    let (left, right) = (
                        run.origin_x_px + glyph.x_px,
                        run.origin_x_px + glyph.x_px + glyph.x_advance_px,
                    );
                    match boxes.iter_mut().find(|b| b.0 == cluster.bytes) {
                        Some(b) => (b.1, b.2) = (b.1.min(left), b.2.max(right)),
                        None => boxes.push((cluster.bytes.clone(), left, right)),
                    }
                }
                boxes.retain(|b| b.2 > b.1);
                // One cluster alone, and any part of it, gives its own box.
                for (bytes, left, right) in &boxes {
                    let first = bytes.start
                        ..bytes.start + source[bytes.start..].chars().next().unwrap().len_utf8();
                    for range in [bytes.clone(), first] {
                        let rects = text.highlight(range.clone());
                        assert_eq!(rects.len(), 1, "{source} {range:?}");
                        assert!(near(rects[0].origin.x, *left), "{source} {range:?}");
                        assert!(near(rects[0].width_end(), *right), "{source} {range:?}");
                        assert!(near(rects[0].origin.y, index as f32 * LINE));
                    }
                }
                // The offset at an edge of a line is that side of the cluster
                // there: on a right-to-left line, the right edge is its start
                // and the left edge the end of what shows.
                let start = boxes.iter().map(|b| b.0.start).min().unwrap();
                let end = boxes.iter().map(|b| b.0.end).max().unwrap();
                assert!(line.bytes().start <= start && end <= line.bytes().end);
                let level = |bytes: &Range<usize>| {
                    clusters.iter().find(|c| &c.bytes == bytes).unwrap().level
                };
                let by_x = |a: &&(Range<usize>, f32, f32), b: &&(Range<usize>, f32, f32)| {
                    a.1.total_cmp(&b.1)
                };
                let (first, last) = (
                    &boxes.iter().min_by(by_x).unwrap().0,
                    &boxes.iter().max_by(by_x).unwrap().0,
                );
                let left = if level(first) % 2 == 1 {
                    first.end
                } else {
                    first.start
                };
                let right = if level(last) % 2 == 1 {
                    last.start
                } else {
                    last.end
                };
                let y = middle(index, LINE);
                assert_eq!(
                    text.offset_at(Point::new(-10.0, y)),
                    left,
                    "{source} {index}"
                );
                assert_eq!(
                    text.offset_at(Point::new(500.0, y)),
                    right,
                    "{source} {index}"
                );
                if boxes.iter().all(|b| level(&b.0) % 2 == 1) {
                    assert_eq!((left, right), (end, start), "{source} {index}");
                }
            }
            // A part of the source on two lines gives a highlight on both.
            let middle_of = |line: usize| {
                let bytes = plan.lines()[line].bytes();
                starts
                    .iter()
                    .copied()
                    .find(|&at| at >= (bytes.start + bytes.end) / 2)
                    .unwrap()
            };
            let rects = text.highlight(middle_of(0)..middle_of(1));
            let mut tops: Vec<f32> = rects.iter().map(|r| r.origin.y).collect();
            tops.dedup();
            assert_eq!(tops, [0.0, LINE], "{source}");
        }
    }
}

#[test]
fn the_offsets_of_a_line_are_those_found_one_by_one() {
    let check = |lines: TextLines, source: &str| {
        let expected: Vec<f32> = boundaries_of_chars(source)
            .map(|at| lines.x_of(at))
            .collect();
        assert_eq!(lines.offsets(source), expected, "{source:?}");
    };
    for provider in providers() {
        for source in [
            "",
            "   ",
            "  one line ",
            "fi e\u{301}a\u{200d}b",
            "ab مرحبا cd",
            "مُحَمَّد 12 ab",
        ] {
            let runs = layout(&provider, case(source, None), LINE);
            check(TextLines::new(source, &runs, LINE), source);
            // Words right to left, some of several characters and some
            // without a glyph.
            let mut at = 0;
            let clusters: Vec<_> = source
                .split_inclusive(' ')
                .enumerate()
                .flat_map(|(index, word)| {
                    let start = at;
                    at += word.len();
                    let level = (index % 2) as u8;
                    let size = 1 + index % 3;
                    let chars: Vec<_> = word.char_indices().collect();
                    chars
                        .chunks(size)
                        .map(|chunk| {
                            let (last, ch) = chunk[chunk.len() - 1];
                            SourceCluster {
                                bytes: start + chunk[0].0..start + last + ch.len_utf8(),
                                level,
                            }
                        })
                        .collect::<Vec<_>>()
                })
                .collect();
            check(
                TextLines::with_clusters(source, &runs, LINE, &clusters),
                source,
            );
            check(
                TextLines::for_editing(source, &runs, LINE, &clusters, None),
                source,
            );
        }
    }
}

fn boundaries_of_chars(source: &str) -> impl Iterator<Item = usize> + '_ {
    source
        .char_indices()
        .map(|(at, _)| at)
        .chain([source.len()])
}
