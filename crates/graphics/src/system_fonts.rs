//! The fonts of the operating system, for the native hosts. macOS, Windows and
//! Linux, and only with the `slug` feature, which draws what they hand over.

use mikui_text::TextSystem;

/// Let `text_system` draw the characters its own fonts lack with fonts of the
/// system. [`WgpuApp`](crate::WgpuApp) and the other hosts of this crate do it
/// by themselves; a host that embeds the renderer with its own text system
/// calls this once.
///
/// Does nothing on a system that is not supported, without the `slug`
/// feature, and on a text system that cannot use such fonts.
pub fn attach_system_fonts(text_system: &dyn TextSystem) {
    #[cfg(all(
        any(target_os = "macos", target_os = "windows", target_os = "linux"),
        feature = "slug"
    ))]
    text_system.attach_system_fonts(native::provider());
    #[cfg(not(all(
        any(target_os = "macos", target_os = "windows", target_os = "linux"),
        feature = "slug"
    )))]
    let _ = text_system;
}

#[cfg(all(
    any(target_os = "macos", target_os = "windows", target_os = "linux"),
    feature = "slug"
))]
mod native {
    use std::sync::{Arc, OnceLock};

    use mikui_native::system_text::{self, FaceId, PathCommand, ShapeRequest, Shaped};
    use mikui_text::system_fonts::{
        SystemFaceKey, SystemFonts, SystemGlyph, SystemPicture, SystemRequest, SystemRun,
        SystemShaped,
    };
    use mikui_text::{cubic_to_quadratics, GlyphOutline, OutlineBounds, OutlineCommand};

    /// Units per em of the native outlines.
    const UNITS_PER_EM: u16 = 1000;
    /// As close to a cubic as this crate's own fonts are converted.
    const TOLERANCE: f64 = UNITS_PER_EM as f64 * 0.0001;

    /// One for the process, so its fonts are kept once.
    pub(super) fn provider() -> Arc<dyn SystemFonts> {
        static PROVIDER: OnceLock<Arc<NativeFonts>> = OnceLock::new();
        let provider = PROVIDER.get_or_init(|| {
            let provider = Arc::new(NativeFonts);
            let warmed = Arc::clone(&provider);
            // Without the thread, the first such text is slower, no more.
            let _ = std::thread::Builder::new()
                .name("mikui-system-fonts".into())
                .spawn(move || warmed.warm());
            provider
        });
        Arc::clone(provider) as Arc<dyn SystemFonts>
    }

    /// Every text asked to be shaped, for tests to look for their own.
    #[cfg(test)]
    pub(crate) static SHAPED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    fn native<'a>(request: &SystemRequest<'a>) -> ShapeRequest<'a> {
        ShapeRequest {
            text: request.text,
            weight: request.weight,
            italic: request.italic,
            language: request.language,
            rtl: request.rtl,
        }
    }

    fn system_shaped(shaped: Shaped) -> SystemShaped {
        let runs = shaped
            .runs
            .into_iter()
            .map(|run| SystemRun {
                face: SystemFaceKey(run.face.0),
                color: run.color,
                glyphs: run
                    .glyphs
                    .into_iter()
                    .map(|glyph| SystemGlyph {
                        glyph_id: glyph.glyph_id,
                        byte: glyph.byte,
                        advance: glyph.advance,
                        x_offset: glyph.x_offset,
                        y_offset: glyph.y_offset,
                    })
                    .collect(),
            })
            .collect();
        SystemShaped {
            runs,
            uncovered: shaped.uncovered,
        }
    }

    struct NativeFonts;

    impl SystemFonts for NativeFonts {
        fn shape(&self, request: &SystemRequest<'_>) -> SystemShaped {
            #[cfg(test)]
            SHAPED.lock().unwrap().push(request.text.to_owned());
            system_shaped(system_text::shape(&native(request)))
        }

        fn shape_in(
            &self,
            request: &SystemRequest<'_>,
            face: SystemFaceKey,
        ) -> Option<SystemShaped> {
            system_text::shape_in(&native(request), FaceId(face.0)).map(system_shaped)
        }

        fn warm(&self) {
            let texts = [
                ("日本語", "ja"),
                ("中文", "zh-Hans"),
                ("한글", "ko"),
                ("ไทย", "th"),
                ("العربية", "ar"),
                ("हिन्दी", "hi"),
                ("😀", "en"),
            ];
            for (text, language) in texts {
                system_text::shape(&ShapeRequest {
                    text,
                    weight: 400,
                    italic: false,
                    language: Some(language),
                    rtl: language == "ar",
                });
            }
        }

        fn outline(&self, face: SystemFaceKey, glyph: u32) -> Option<GlyphOutline> {
            let commands = quadratics(&system_text::outline(FaceId(face.0), glyph)?);
            Some(GlyphOutline {
                units_per_em: UNITS_PER_EM,
                ink_bounds: OutlineBounds::of(&commands),
                commands,
            })
        }

        fn picture(&self, face: SystemFaceKey, glyph: u32, size_px: u32) -> Option<SystemPicture> {
            let picture = system_text::picture(FaceId(face.0), glyph, size_px)?;
            Some(SystemPicture {
                width: picture.width,
                height: picture.height,
                left: picture.left,
                top: picture.top,
                em_width: picture.em_width,
                em_height: picture.em_height,
                rgba: picture.rgba.into(),
            })
        }

        fn language(&self) -> Option<String> {
            system_text::language()
        }

        fn line_breaks(&self, text: &str, language: Option<&str>) -> Option<Vec<usize>> {
            system_text::line_breaks(text, language)
        }
    }

    fn quadratics(path: &[PathCommand]) -> Vec<OutlineCommand> {
        let mut commands = Vec::with_capacity(path.len());
        // Where a cubic starts from, and where closing a contour goes back to.
        let (mut at, mut start) = ([0.0f32; 2], [0.0f32; 2]);
        for &command in path {
            match command {
                PathCommand::MoveTo { x, y } => {
                    (at, start) = ([x, y], [x, y]);
                    commands.push(OutlineCommand::MoveTo { x, y });
                }
                PathCommand::LineTo { x, y } => {
                    at = [x, y];
                    commands.push(OutlineCommand::LineTo { x, y });
                }
                PathCommand::QuadTo { cx, cy, x, y } => {
                    at = [x, y];
                    commands.push(OutlineCommand::QuadTo { cx, cy, x, y });
                }
                PathCommand::CubicTo {
                    c1x,
                    c1y,
                    c2x,
                    c2y,
                    x,
                    y,
                } => {
                    let points = [at, [c1x, c1y], [c2x, c2y], [x, y]].map(|p| p.map(f64::from));
                    at = [x, y];
                    // The tolerance test never passes on a coordinate that is
                    // not finite.
                    if points.iter().flatten().all(|c| c.is_finite()) {
                        cubic_to_quadratics(points, TOLERANCE, &mut |[cx, cy], [x, y]| {
                            commands.push(OutlineCommand::QuadTo {
                                cx: cx as f32,
                                cy: cy as f32,
                                x: x as f32,
                                y: y as f32,
                            });
                        });
                    }
                }
                PathCommand::Close => {
                    at = start;
                    commands.push(OutlineCommand::Close);
                }
            }
        }
        commands
    }
}

/// Fonts of the machine, so properties only: never the names of its fonts.
#[cfg(all(
    test,
    any(target_os = "macos", target_os = "windows", target_os = "linux"),
    native_shell,
    feature = "slug"
))]
mod tests {
    use mikui_text::{LayoutSpec, TextRenderClass};
    use mikui_vector::{SlugBlobCache, SlugConfig};

    use crate::scene::{ImageSource, Primitive, Text};
    use crate::types::{Color, FontFaceId, FontWeight, Point, Rect, Size, TextAlign, TextStyle};
    use crate::{Scene, WgpuApp};

    fn app() -> WgpuApp {
        WgpuApp::new(Scene::new(Size::new(640.0, 480.0)))
    }

    /// The text as an app without any setting draws it.
    fn draw(app: &WgpuApp, content: &str) -> Vec<Primitive> {
        let text = Text {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(600.0, 48.0)),
            content: content.to_owned(),
            style: TextStyle {
                base_direction: Default::default(),
                font: FontFaceId(0),
                font_size_px: 24.0,
                line_height_px: 36.0,
                color: Color::rgb(0.0, 0.0, 0.0),
                align: TextAlign::Start,
                weight: FontWeight::Regular,
            },
        };
        crate::slug_text::expand_slug_text(
            &[Primitive::Text(text)],
            app.slug_font_id(),
            None,
            None,
            mikui_text::HintingMode::None,
            2.0,
            &**app.text_system(),
            &mut SlugBlobCache::new(SlugConfig::new(4, 4, 1)),
        )
    }

    /// Whether the machine has a font for `content`. macOS always does. A
    /// Linux system may lack it, and a test then has nothing to say, unless the
    /// fonts are installed on purpose.
    fn has_font(content: &str) -> bool {
        #[cfg(target_os = "linux")]
        if !mikui_native::system_text::__debug_has_font(content, None) {
            assert!(
                std::env::var_os("MIKUI_REQUIRE_SYSTEM_FONTS").is_none(),
                "{content} would be skipped"
            );
            println!("SKIPPED {content}: no font");
            return false;
        }
        let _ = content;
        true
    }

    #[test]
    fn an_app_draws_other_scripts_and_emoji_with_no_setting() {
        let app = app();
        // A Windows server may lack the fonts of the other scripts.
        let scripts: &[&str] = if cfg!(target_os = "windows") {
            &["العربية", "עברית", "😀"]
        } else {
            &["日本語", "हिन्दी", "ภาษาไทย", "العربية", "עברית", "😀"]
        };
        for &content in scripts {
            if !has_font(content) {
                continue;
            }
            let spec = LayoutSpec {
                font_id: app.slug_font_id().unwrap(),
                font_size_px: 24.0,
                ..LayoutSpec::default()
            };
            let runs = app.text_system().layout(content, &spec, None);
            assert!(
                runs.iter()
                    .all(|run| run.render_class == TextRenderClass::Slug),
                "no box: {content}"
            );
            let painted = draw(&app, content);
            assert!(!painted.is_empty(), "{content}");
            for primitive in &painted {
                match primitive {
                    Primitive::SlugGlyph(glyph) => assert!(!glyph.blob.curves.is_empty()),
                    Primitive::Image(image) => {
                        let ImageSource::Pixels { rgba, .. } = &image.source else {
                            panic!("pixels: {content}");
                        };
                        assert!(rgba.iter().skip(3).step_by(4).any(|&alpha| alpha > 0));
                    }
                    other => panic!("{content}: {other:?}"),
                }
            }
        }
    }

    #[test]
    fn a_cluster_is_never_split_between_two_fonts() {
        let app = app();
        let spec = LayoutSpec {
            font_id: app.slug_font_id().unwrap(),
            ..LayoutSpec::default()
        };
        // The system shapes these two characters with two fonts.
        let runs = app.text_system().layout("日\u{651}", &spec, None);
        let glyphs: usize = runs.iter().map(|run| run.glyphs.len()).sum();
        assert_eq!(runs.len(), 1, "one face");
        // A box is one glyph of the bitmap face.
        if runs[0].render_class == TextRenderClass::Bitmap {
            assert_eq!(glyphs, 1);
        }
    }

    /// Joiners and selectors must not make a good cluster look split.
    #[test]
    fn a_cluster_with_joiners_or_selectors_is_no_box() {
        let app = app();
        let spec = LayoutSpec {
            font_id: app.slug_font_id().unwrap(),
            ..LayoutSpec::default()
        };
        for text in [
            "👨\u{200d}🚀\u{200d}👨",
            "❤\u{fe0f}\u{200d}🔥",
            "1\u{fe0f}\u{20e3}",
            "日\u{e0100}",
            "日\u{34f}",
            "क\u{94d}\u{200d}ष",
            "क\u{94d}\u{200c}ष",
            "م\u{200d}",
        ] {
            if !has_font(text) {
                continue;
            }
            let runs = app.text_system().layout(text, &spec, None);
            assert!(
                runs.iter()
                    .all(|run| run.render_class == TextRenderClass::Slug),
                "no box: {text:?}"
            );
        }
    }

    #[test]
    fn two_apps_look_a_text_up_once() {
        // No other test lays this out.
        let content = "פעמייםבלבד";
        if !has_font(content) {
            return;
        }
        draw(&app(), content);
        draw(&app(), content);
        let shaped = super::native::SHAPED.lock().unwrap();
        assert_eq!(shaped.iter().filter(|text| *text == content).count(), 1);
    }
}
