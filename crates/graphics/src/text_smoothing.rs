//! The weight of the text in a window.

use crate::types::{linear_to_srgb, Color};
use crate::TextSmoothing;

/// What chooses the weight of a run: the renderer's setting, which a part of
/// the scene can replace, and what `auto` gives here. With no setting, nothing
/// is weighed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Weighing {
    pub(crate) setting: Option<TextSmoothing>,
    pub(crate) system_weighs: bool,
}

impl Weighing {
    pub(crate) fn here(setting: Option<TextSmoothing>) -> Self {
        Self {
            setting,
            system_weighs: cfg!(target_os = "macos"),
        }
    }

    /// Whether a run inside `part`, the innermost part with its own setting,
    /// takes the system's weight.
    pub(crate) fn weighs(self, part: Option<TextSmoothing>) -> bool {
        self.system_weighs
            && self
                .setting
                .is_some_and(|setting| part.unwrap_or(setting) == TextSmoothing::Auto)
    }
}

/// The outset of the outlines of a run of `color`, `ppem` device pixels high,
/// in 1/4096 em. The alpha of the colour does not count.
pub(crate) fn outset(color: Color, ppem: f32) -> u16 {
    let luminance = linear_to_srgb(mikui_color::relative_luminance(color.into()));
    mikui_text::system_text_outset(luminance, ppem)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mikui_text::{
        CompositeTextSystem, FontId, FontQuery, GlyphCacheKey, GlyphImage, GlyphOutline,
        HintingMode, LayoutRun, LayoutSpec, OutlineKey, SfntFace, TextError, TextSystem,
    };
    use mikui_vector::{SlugBlobCache, SlugConfig};
    use mikui_vector2d_wgpu::PlacedSlugGlyph;

    use super::*;
    use crate::slug_text::{expand_slug_text, expand_slug_text_in};
    use crate::types::{
        FontFaceId, FontWeight, NodeTransform, Point, Primitive, Rect, Size, Text, TextAlign,
        TextStyle,
    };

    const LATO: &[u8] = include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf");
    const WORD: &str = "Hamburgefonts";

    fn system() -> (CompositeTextSystem, FontId) {
        let mut system = CompositeTextSystem::new();
        let face = system
            .register_sfnt_face(Arc::from(LATO.to_vec()), 0)
            .expect("Lato registers");
        (system, face)
    }

    fn cache() -> SlugBlobCache {
        SlugBlobCache::new(SlugConfig::new(16, 16, 1))
    }

    fn text(content: &str, color: Color) -> Primitive {
        Primitive::Text(Text {
            rect: Rect::new(Point::new(4.0, 8.0), Size::new(400.0, 20.0)),
            content: content.to_string(),
            style: TextStyle {
                base_direction: Default::default(),
                font: FontFaceId(0),
                font_size_px: 14.0,
                line_height_px: 20.0,
                color,
                align: TextAlign::Start,
                weight: FontWeight::Regular,
            },
        })
    }

    fn glyphs(primitives: &[Primitive]) -> Vec<PlacedSlugGlyph> {
        primitives
            .iter()
            .filter_map(|primitive| match primitive {
                Primitive::SlugGlyph(glyph) => Some(glyph.clone()),
                _ => None,
            })
            .collect()
    }

    fn draw(
        system: &dyn TextSystem,
        face: FontId,
        primitives: &[Primitive],
        cache: &mut SlugBlobCache,
        weigh: bool,
    ) -> Vec<PlacedSlugGlyph> {
        let expanded = expand_slug_text_in(
            primitives,
            Some(face),
            None,
            None,
            HintingMode::None,
            1.0,
            system,
            cache,
            &mut (),
            Weighing {
                setting: Some(TextSmoothing::Auto),
                system_weighs: weigh,
            },
        );
        let glyphs = glyphs(&expanded);
        assert!(!glyphs.is_empty());
        glyphs
    }

    const BLACK: Color = Color::rgb(0.0, 0.0, 0.0);
    const GREY: Color = Color::rgb(0.5, 0.5, 0.5);
    const WHITE: Color = Color::rgb(1.0, 1.0, 1.0);

    #[test]
    fn only_auto_where_the_system_weighs_gives_the_weight() {
        let weighs = |setting, system_weighs, part| {
            Weighing {
                setting: Some(setting),
                system_weighs,
            }
            .weighs(part)
        };
        let (auto, plain) = (TextSmoothing::Auto, TextSmoothing::Antialiased);
        assert_eq!(TextSmoothing::default(), auto);
        assert!(weighs(auto, true, None));
        assert!(weighs(plain, true, Some(auto)));
        assert!(!weighs(auto, true, Some(plain)));
        assert!(!weighs(plain, true, None));
        assert!(!weighs(auto, false, None));
        assert!(!weighs(plain, false, Some(auto)));
        let here = Weighing::here(Some(auto)).weighs(None);
        assert_eq!(here, cfg!(target_os = "macos"));
    }

    #[test]
    fn a_part_is_weighed_only_once_a_setting_was_given() {
        let (system, face) = system();
        let mut cache = cache();
        let word = text(WORD, BLACK);
        let part = [
            Primitive::PushTextSmoothing(TextSmoothing::Auto),
            word.clone(),
            Primitive::PopTextSmoothing,
        ];
        let mut blobs = |primitives: &[Primitive], setting| {
            let expanded = expand_slug_text_in(
                primitives,
                Some(face),
                None,
                None,
                HintingMode::None,
                1.0,
                &system,
                &mut cache,
                &mut (),
                Weighing {
                    setting,
                    system_weighs: true,
                },
            );
            let blobs: Vec<_> = glyphs(&expanded).into_iter().map(|g| g.blob).collect();
            assert!(!blobs.is_empty());
            blobs
        };
        let word = [word];
        let plain = blobs(&word, Some(TextSmoothing::Antialiased));
        let heavy = blobs(&word, Some(TextSmoothing::Auto));
        assert!(plain != heavy);
        assert!(blobs(&part, None) == plain, "never set");
        assert!(blobs(&part, Some(TextSmoothing::Antialiased)) == heavy);
    }

    /// The glyphs are the same but for their outlines.
    fn assert_same_placement(a: &[PlacedSlugGlyph], b: &[PlacedSlugGlyph]) {
        assert_eq!(a.len(), b.len());
        for (a, b) in a.iter().zip(b) {
            assert_eq!(a.origin_px, b.origin_px);
            assert_eq!(a.scale_px_per_unit, b.scale_px_per_unit);
            assert_eq!(a.color, b.color);
        }
    }

    #[test]
    fn the_weight_changes_the_outlines_and_nothing_else() {
        let (system, face) = system();
        let mut cache = cache();
        let word = [text(WORD, BLACK)];
        let plain = draw(&system, face, &word, &mut cache, false);
        let heavy = draw(&system, face, &word, &mut cache, true);
        assert_same_placement(&plain, &heavy);
        for (plain, heavy) in plain.iter().zip(&heavy) {
            assert!(plain.blob != heavy.blob);
        }
    }

    #[test]
    fn the_colour_chooses_the_outline_and_its_alpha_does_not() {
        let (system, face) = system();
        let mut cache = cache();
        let mut of = |color| {
            let glyph = draw(&system, face, &[text("H", color)], &mut cache, true);
            Arc::clone(&glyph[0].blob)
        };
        let (black, grey, white) = (of(BLACK), of(GREY), of(WHITE));
        assert!(black != grey && grey != white && black != white);
        assert!(Arc::ptr_eq(&white, &of(WHITE.with_alpha(0.5))));
        let ppem = 14.0;
        assert!(outset(BLACK, ppem) < outset(GREY, ppem));
        assert!(outset(GREY, ppem) < outset(WHITE, ppem));
    }

    /// The outlines built after the first of `frames`, which all weigh.
    fn built_after_the_first(frames: impl Iterator<Item = Vec<Primitive>>) -> u64 {
        let (system, face) = system();
        let mut cache = cache();
        let mut first = None;
        for frame in frames {
            draw(&system, face, &frame, &mut cache, true);
            first.get_or_insert_with(|| cache.misses());
        }
        cache.misses() - first.expect("a frame")
    }

    /// `step` of `steps`, from 0 to 1.
    fn part(step: u16, steps: u16) -> f32 {
        f32::from(step) / f32::from(steps - 1)
    }

    #[test]
    fn a_fade_of_the_opacity_builds_no_outline() {
        let frames = (0..30).map(|step| vec![text(WORD, BLACK.with_alpha(part(step, 30)))]);
        assert_eq!(built_after_the_first(frames), 0);
    }

    #[test]
    fn a_fade_of_the_colour_builds_one_outline_for_each_step_of_the_rule() {
        let mut different: Vec<char> = WORD.chars().collect();
        different.sort_unstable();
        different.dedup();
        let frames = (0..60).map(|step| {
            let level = part(step, 60);
            vec![text(WORD, Color::rgb(level, level, level))]
        });
        let built = built_after_the_first(frames);
        let most = 4 * different.len() as u64;
        assert!(built > 0 && built <= most, "{built} built, at most {most}");
        println!("black to white: {built} outlines after the first frame, at most {most}");
    }

    #[test]
    fn a_small_zoom_builds_no_outline() {
        let frames = (0..20).map(|step| {
            vec![
                Primitive::PushTransform(NodeTransform {
                    pivot: Point::new(0.0, 0.0),
                    rotation: 0.0,
                    scale: 0.95 + 0.05 * part(step, 20),
                    opacity: 1.0,
                }),
                text(WORD, WHITE),
                Primitive::PopTransform,
            ]
        });
        assert_eq!(built_after_the_first(frames), 0);
    }

    #[test]
    fn antialiased_draws_the_outlines_of_the_public_function() {
        let (system, face) = system();
        let mut cache = cache();
        let word = [text(WORD, WHITE)];
        let public = expand_slug_text(
            &word,
            Some(face),
            None,
            None,
            HintingMode::None,
            1.0,
            &system,
            &mut cache,
        );
        let weigh = Weighing::here(Some(TextSmoothing::Antialiased)).weighs(None);
        let chosen = draw(&system, face, &word, &mut cache, weigh);
        let public = glyphs(&public);
        assert_same_placement(&public, &chosen);
        for (public, chosen) in public.iter().zip(&chosen) {
            assert!(Arc::ptr_eq(&public.blob, &chosen.blob));
        }
    }

    /// The shader covers half a pixel around an outline, so the quad must hold
    /// that much more than the box of the heavier outline.
    #[test]
    fn the_quad_of_a_weighted_glyph_holds_its_new_box() {
        let (system, face) = system();
        let mut cache = cache();
        let sfnt = system.sfnt_face(face).expect("Lato");
        let placed = draw(&system, face, &[text(WORD, WHITE)], &mut cache, true);
        for (glyph, ch) in placed.iter().zip(WORD.chars()) {
            let outline = sfnt
                .glyph_outline(sfnt.glyph_index(ch).expect("mapped"))
                .expect("decodes");
            let bounds = mikui_text::outset_outline(&outline, outset(WHITE, 14.0)).ink_bounds;
            assert!(bounds.max_y > outline.ink_bounds.max_y, "{ch} rises");
            let quad = glyph.quad(1.0);
            // The baseline as the quad has it: on a whole pixel.
            let baseline = glyph.origin_px[1].round();
            let top = baseline - bounds.max_y * glyph.scale_px_per_unit;
            let bottom = baseline - bounds.min_y * glyph.scale_px_per_unit;
            assert!(quad.min[1] <= top - 0.499, "{ch}: {} {top}", quad.min[1]);
            assert!(
                quad.max[1] >= bottom + 0.499,
                "{ch}: {} {bottom}",
                quad.max[1]
            );
        }
    }

    /// Gives outlines as a face of the system does: without an SFNT face.
    struct Outlines(CompositeTextSystem);

    impl TextSystem for Outlines {
        fn resolve_font(&self, query: &FontQuery) -> Option<FontId> {
            self.0.resolve_font(query)
        }

        fn register_font_bytes(&self, bytes: Arc<[u8]>, index: u32) -> Result<FontId, TextError> {
            self.0.register_font_bytes(bytes, index)
        }

        fn layout(&self, text: &str, spec: &LayoutSpec, width: Option<f32>) -> Vec<LayoutRun> {
            self.0.layout(text, spec, width)
        }

        fn rasterize(&self, key: GlyphCacheKey) -> Result<GlyphImage, TextError> {
            self.0.rasterize(key)
        }

        fn glyph_outline(&self, key: &OutlineKey) -> Result<GlyphOutline, TextError> {
            let face: &SfntFace = self.0.sfnt_face(key.font_id).expect("Lato");
            Ok(face
                .glyph_outline(u16::try_from(key.glyph_id).expect("a glyph of Lato"))
                .expect("decodes"))
        }

        fn families(&self) -> Vec<String> {
            self.0.families()
        }
    }

    #[test]
    fn an_outline_of_the_system_takes_the_weight_too() {
        let (system, face) = system();
        let system = Outlines(system);
        let mut cache = cache();
        let word = [text("H", BLACK)];
        let plain = draw(&system, face, &word, &mut cache, false);
        let heavy = draw(&system, face, &word, &mut cache, true);
        assert_same_placement(&plain, &heavy);
        assert!(plain[0].blob != heavy[0].blob);
    }
}

#[cfg(all(test, feature = "gpu-tests", native_shell))]
mod gpu_tests {
    use super::*;
    use crate::types::{
        CornerRadii, FontFaceId, FontWeight, Point, Primitive, Quad, Rect, Size, Text, TextAlign,
        TextStyle,
    };
    use crate::{DebugFrame, Scene};

    const SIZE: (u32, u32) = (128, 32);
    const BLACK: Color = Color::rgb(0.0, 0.0, 0.0);
    const WHITE: Color = Color::rgb(1.0, 1.0, 1.0);

    struct Picture {
        frame: DebugFrame,
        fonts: crate::DefaultFonts,
    }

    impl Picture {
        fn new() -> Self {
            Self {
                frame: DebugFrame::new(SIZE.0, SIZE.1).expect("these tests need a GPU"),
                fonts: crate::default_fonts(),
            }
        }

        fn scene(content: &str, color: Color, ground: Color) -> Scene {
            let size = Size::new(SIZE.0 as f32, SIZE.1 as f32);
            let mut scene = Scene::new(size);
            scene.primitives.push(Primitive::Quad(Quad {
                rect: Rect::new(Point::new(0.0, 0.0), size),
                fill: ground,
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            }));
            scene.primitives.push(Primitive::Text(Text {
                rect: Rect::new(Point::new(4.0, 4.0), Size::new(120.0, 20.0)),
                content: content.to_string(),
                style: TextStyle {
                    base_direction: Default::default(),
                    font: FontFaceId(0),
                    font_size_px: 14.0,
                    line_height_px: 20.0,
                    color,
                    align: TextAlign::Start,
                    weight: FontWeight::Regular,
                },
            }));
            scene
        }

        /// The green byte of each pixel, and how far it is from `ground`.
        fn ink(&mut self, content: &str, color: Color, ground: Color, weigh: bool) -> Vec<u8> {
            self.frame.switches().weigh_text = weigh;
            let scene = Self::scene(content, color, ground);
            let fonts = [self.fonts.regular, self.fonts.bold, self.fonts.medium];
            let pixels = self.frame.picture(&scene, &self.fonts.text_system, fonts);
            let ground = (ground.g * 255.0).round() as u8;
            pixels
                .chunks_exact(4)
                .map(|pixel| pixel[1].abs_diff(ground))
                .collect()
        }
    }

    #[test]
    fn the_weight_adds_the_ink_of_the_system() {
        let mut picture = Picture::new();
        let mut ratio = |color, ground| {
            let mut total = |weigh| {
                let ink = picture.ink("Hamburgefonts", color, ground, weigh);
                ink.iter().map(|&value| u32::from(value)).sum::<u32>()
            };
            let plain = total(false);
            assert!(plain > 0, "the word shows");
            f64::from(total(true)) / f64::from(plain)
        };
        let (dark, light) = (ratio(BLACK, WHITE), ratio(WHITE, BLACK));
        println!(
            "ink with the weight over without: dark on light {dark:.3}, light on dark {light:.3}"
        );
        assert!((dark - 1.175).abs() <= 0.05, "dark on light {dark:.3}");
        assert!((light - 1.476).abs() <= 0.05, "light on dark {light:.3}");
    }
}
