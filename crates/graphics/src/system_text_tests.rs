//! Drawing text of fonts of the system, against a scripted provider.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use mikui_text::system_fonts::{
    SystemFaceKey, SystemFonts, SystemGlyph, SystemPicture, SystemRequest, SystemRun, SystemShaped,
};
use mikui_text::{
    FontId, GlyphOutline, HintingMode, LayoutSpec, OutlineBounds, OutlineCommand, TextRenderClass,
    TextSystem,
};
use mikui_vector::{SlugBlobCache, SlugConfig};

use crate::scene::{ImageSource, Primitive, Text};
use crate::slug_text::expand_slug_text;
use crate::tessellation::tessellate_primitives;
use crate::types::{Color, FontFaceId, FontWeight, Point, Rect, Size, TextAlign, TextStyle};

/// A glyph with an empty outline, one without an outline, one without a
/// picture, and a character that no font has.
const BLANK: char = '\u{3000}';
const FAILS: char = '失';
const NO_PICTURE: char = '🚫';
const NO_FONT: char = '\u{10fffd}';

#[derive(Default)]
struct Scripted {
    shapes: AtomicUsize,
    outlines: AtomicUsize,
    pictures: AtomicUsize,
}

impl Scripted {
    fn calls(&self) -> [usize; 3] {
        [&self.shapes, &self.outlines, &self.pictures].map(|count| count.load(Ordering::Relaxed))
    }
}

impl SystemFonts for Scripted {
    fn shape(&self, request: &SystemRequest<'_>) -> SystemShaped {
        self.shapes.fetch_add(1, Ordering::Relaxed);
        let mut shaped = SystemShaped::default();
        for (byte, c) in request.text.char_indices() {
            if c == NO_FONT {
                shaped.uncovered.push(byte as u32);
                continue;
            }
            let color = c >= '\u{1f000}';
            let glyph = SystemGlyph {
                glyph_id: c as u32,
                byte: byte as u32,
                advance: if c == '\u{301}' { 0.0 } else { 1.0 },
                x_offset: 0.0,
                y_offset: 0.0,
            };
            shaped.runs.push(SystemRun {
                face: SystemFaceKey(u64::from(color)),
                color,
                glyphs: vec![glyph],
            });
        }
        shaped
    }

    fn outline(&self, _face: SystemFaceKey, glyph: u32) -> Option<GlyphOutline> {
        self.outlines.fetch_add(1, Ordering::Relaxed);
        let c = char::from_u32(glyph)?;
        if c == FAILS || c == '\u{301}' {
            return None;
        }
        let corner = |x, y| OutlineCommand::LineTo { x, y };
        let commands = if c == BLANK {
            Vec::new()
        } else {
            vec![
                OutlineCommand::MoveTo { x: 100.0, y: 0.0 },
                corner(900.0, 0.0),
                corner(900.0, 800.0),
                corner(100.0, 800.0),
                OutlineCommand::Close,
            ]
        };
        Some(GlyphOutline {
            units_per_em: 1000,
            ink_bounds: OutlineBounds::of(&commands),
            commands,
        })
    }

    fn picture(&self, _face: SystemFaceKey, glyph: u32, size_px: u32) -> Option<SystemPicture> {
        self.pictures.fetch_add(1, Ordering::Relaxed);
        if char::from_u32(glyph) == Some(NO_PICTURE) {
            return None;
        }
        Some(SystemPicture {
            width: size_px,
            height: size_px,
            left: 0.0,
            top: 0.75,
            em_width: 1.0,
            em_height: 1.0,
            rgba: vec![255; (size_px * size_px * 4) as usize].into(),
        })
    }

    fn language(&self) -> Option<String> {
        None
    }
}

struct Painter {
    system: mikui_text::CompositeTextSystem,
    font: Option<FontId>,
    provider: Arc<Scripted>,
    cache: SlugBlobCache,
}

impl Painter {
    fn new() -> Self {
        let fonts = crate::default_fonts();
        let provider = Arc::new(Scripted::default());
        fonts.text_system.attach_system_fonts(provider.clone());
        Self {
            system: fonts.text_system,
            font: Some(fonts.regular),
            provider,
            cache: SlugBlobCache::new(SlugConfig::new(4, 4, 1)),
        }
    }

    fn paint(&mut self, primitives: &[Primitive], hinting: HintingMode) -> Vec<Primitive> {
        expand_slug_text(
            primitives,
            self.font,
            None,
            None,
            hinting,
            1.0,
            &self.system,
            &mut self.cache,
        )
    }

    fn text(&mut self, content: &str, size: f32, width: f32, color: Color) -> Vec<Primitive> {
        let text = Text {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(width, size * 2.0)),
            content: content.to_owned(),
            style: TextStyle {
                base_direction: Default::default(),
                font: FontFaceId(0),
                font_size_px: size,
                line_height_px: size * 1.5,
                color,
                align: TextAlign::Start,
                weight: FontWeight::Regular,
            },
        };
        self.paint(&[Primitive::Text(text)], HintingMode::None)
    }

    fn plain(&mut self, content: &str) -> Vec<Primitive> {
        self.text(content, 16.0, 400.0, Color::rgb(0.0, 0.0, 0.0))
    }
}

/// Outline glyphs, pictures, boxes of the bitmap face, and plain text left
/// for the bitmap pass.
fn counts(primitives: &[Primitive]) -> [usize; 4] {
    let mut counts = [0; 4];
    for primitive in primitives {
        match primitive {
            Primitive::SlugGlyph(_) => counts[0] += 1,
            Primitive::Image(_) => counts[1] += 1,
            Primitive::PositionedText { run, .. }
                if run.render_class == TextRenderClass::Bitmap =>
            {
                counts[2] += run.glyphs.len()
            }
            Primitive::Text(_) => counts[3] += 1,
            _ => {}
        }
    }
    counts
}

#[test]
fn a_blank_glyph_draws_nothing_and_is_asked_for_once() {
    let mut painter = Painter::new();
    let text = format!("日{BLANK}本");
    assert_eq!(counts(&painter.plain(&text)), [2, 0, 0, 0]);
    assert_eq!(painter.provider.calls()[1], 3);
    assert_eq!(counts(&painter.plain(&text)), [2, 0, 0, 0]);
    assert_eq!(painter.provider.calls()[1], 3);
    assert_eq!(painter.cache.len(), 2);
}

#[test]
fn a_cluster_that_cannot_be_drawn_is_one_box() {
    let mut painter = Painter::new();
    // Two glyphs without outlines, one cluster.
    let text = format!("{FAILS}\u{301}");
    for _ in 0..2 {
        let painted = painter.plain(&text);
        assert_eq!(counts(&painted), [0, 0, 1, 0]);
        let triangles = tessellate_primitives(&painted, &painter.system, 1.0);
        assert!(!triangles.is_empty(), "the box has ink");
    }
    assert_eq!(painter.provider.calls(), [1, 2, 0]);
}

#[test]
fn a_color_glyph_without_a_picture_is_one_box() {
    let mut painter = Painter::new();
    let text = NO_PICTURE.to_string();
    for _ in 0..2 {
        assert_eq!(counts(&painter.plain(&text)), [0, 0, 1, 0]);
    }
    assert_eq!(painter.provider.calls(), [1, 0, 1]);
}

#[test]
fn what_no_font_has_is_drawn_as_a_box_with_either_face() {
    for bitmap in [false, true] {
        let mut painter = Painter::new();
        if bitmap {
            painter.font = None;
        }
        let painted = painter.plain(&NO_FONT.to_string());
        assert_eq!(counts(&painted), [0, 0, 1, 0], "bitmap: {bitmap}");
        let triangles = tessellate_primitives(&painted, &painter.system, 1.0);
        assert!(!triangles.is_empty());
        assert_eq!(painter.provider.calls(), [1, 0, 0]);
    }
}

#[test]
fn text_of_pictures_only_is_drawn_from_its_runs() {
    for bitmap in [false, true] {
        let mut painter = Painter::new();
        if bitmap {
            painter.font = None;
        }
        assert_eq!(counts(&painter.plain("😀😀")), [0, 2, 0, 0]);
        // The second time from what is stored.
        painter.plain("😀😀");
        assert_eq!(painter.provider.calls(), [1, 0, 1]);
    }
}

#[test]
fn a_bitmap_face_keeps_its_own_characters_next_to_the_system() {
    let mut painter = Painter::new();
    painter.font = None;
    assert_eq!(counts(&painter.plain("ab日")), [1, 0, 2, 0]);
    // Covered text is left as it was.
    assert_eq!(counts(&painter.plain("ab")), [0, 0, 0, 1]);
}

#[test]
fn a_box_a_pixel_too_narrow_stays_with_the_system() {
    let mut painter = Painter::new();
    let painted = painter.text("日", 16.0, 15.0, Color::rgb(0.0, 0.0, 0.0));
    assert_eq!(counts(&painted), [1, 0, 0, 0]);
    let painted = painter.text("😀", 16.0, 15.0, Color::rgb(0.0, 0.0, 0.0));
    assert_eq!(counts(&painted), [0, 1, 0, 0]);
}

#[test]
fn painting_measured_text_asks_nothing_to_be_shaped() {
    let mut painter = Painter::new();
    let spec = LayoutSpec {
        font_id: painter.font.unwrap(),
        font_size_px: 16.0,
        line_height_px: 24.0,
        ..LayoutSpec::default()
    };
    painter.system.layout("A日😀", &spec, Some(400.0));
    let measured = painter.provider.calls();
    assert_eq!(measured, [1, 0, 0]);
    painter.plain("A日😀");
    assert_eq!(painter.provider.calls(), [1, 1, 1]);
    painter.plain("A日😀");
    assert_eq!(painter.provider.calls(), [1, 1, 1]);
}

#[test]
fn one_stored_outline_serves_every_size_even_with_hinting() {
    let mut painter = Painter::new();
    let spec = LayoutSpec {
        font_id: painter.font.unwrap(),
        ..LayoutSpec::default()
    };
    for size in [16.0, 32.0] {
        let spec = LayoutSpec {
            font_size_px: size,
            ..spec.clone()
        };
        let positioned: Vec<_> = painter
            .system
            .layout("日", &spec, None)
            .into_iter()
            .map(|run| Primitive::PositionedText {
                run: Arc::new(run),
                origin: Point::new(0.0, 0.0),
                color: Color::rgb(0.0, 0.0, 0.0),
            })
            .collect();
        let painted = painter.paint(&positioned, HintingMode::Full);
        assert_eq!(counts(&painted), [1, 0, 0, 0]);
    }
    assert_eq!(painter.cache.len(), 1);
    assert_eq!(painter.provider.calls()[1], 1);
}

#[test]
fn pictures_stand_in_their_place_and_take_only_the_alpha_of_the_text() {
    let mut painter = Painter::new();
    let color = Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 0.5,
    };
    let painted = painter.text("😀", 20.0, 400.0, color);
    let [Primitive::Image(image)] = painted.as_slice() else {
        panic!("one picture: {painted:?}");
    };
    assert_eq!(image.rect.size, Size::new(20.0, 20.0));
    let ImageSource::Pixels { opacity, width, .. } = image.source else {
        panic!("pixels");
    };
    // The first stored size that is not smaller than the text.
    assert_eq!((opacity, width), (0.5, 24));
}
