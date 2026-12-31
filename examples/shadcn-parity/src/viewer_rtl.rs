//! The interactive language example from the Base UI Button page.

use mikui_core::components::{
    ButtonIconPosition, ButtonSize, Component, Select, SelectOption, View,
};
use mikui_core::headless::ButtonVariant;
use mikui_core::layout::Direction;

use super::viewer_button::{button, icon_button, with_icon, ARROW_LEFT, PLUS};

const ARROW_RIGHT: &str = r#"<path d="M5 12h14m-7-7 7 7-7 7"/>"#;
const DEFAULT_LANGUAGE: usize = 1;

struct Language {
    code: &'static str,
    name: &'static str,
    direction: Direction,
    button: &'static str,
    delete: &'static str,
    submit: &'static str,
    loading: &'static str,
}

const LANGUAGES: [Language; 3] = [
    Language {
        code: "en",
        name: "English",
        direction: Direction::Ltr,
        button: "Button",
        delete: "Delete",
        submit: "Submit",
        loading: "Loading",
    },
    Language {
        code: "ar",
        name: "Arabic (العربية)",
        direction: Direction::Rtl,
        button: "زر",
        delete: "حذف",
        submit: "إرسال",
        loading: "جاري التحميل",
    },
    Language {
        code: "he",
        name: "Hebrew (עברית)",
        direction: Direction::Rtl,
        button: "כפתור",
        delete: "מחק",
        submit: "שלח",
        loading: "טוען",
    },
];

/// Puts the Noto faces of the browser panes behind each primary face, which
/// are the regular, medium and bold one in this order: each takes the script
/// faces of its own weight, then `after`.
#[cfg(feature = "webgpu-canvas")]
pub(super) fn configure_bidi_labels(
    text_system: &mut mikui_text::CompositeTextSystem,
    primary_faces: &[mikui_text::FontId],
    after: &[mikui_text::FontId],
) -> Result<(), &'static str> {
    macro_rules! weight {
        ($name:literal) => {
            [
                &include_bytes!(concat!("../fonts/arabic/NotoSansArabic-", $name, ".ttf"))[..],
                &include_bytes!(concat!("../fonts/hebrew/NotoSansHebrew-", $name, ".ttf"))[..],
            ]
        };
    }
    let weights = [weight!("Regular"), weight!("Medium"), weight!("Bold")];
    for (&face, scripts) in primary_faces.iter().zip(weights) {
        let mut chain = Vec::new();
        for bytes in scripts {
            let script = text_system
                .register_sfnt_face(std::sync::Arc::from(bytes), 0)
                .map_err(|_| "Cannot load a Noto script face")?;
            chain.push(script);
        }
        chain.extend_from_slice(after);
        text_system
            .set_fallback_chain(face, &chain)
            .map_err(|_| "Cannot configure the fallback fonts")?;
    }
    text_system.enable_bidi_labels();
    Ok(())
}

fn language_index(search: &str) -> usize {
    search
        .trim_start_matches('?')
        .split('&')
        .find_map(|pair| pair.strip_prefix("lang="))
        .and_then(|code| LANGUAGES.iter().position(|language| language.code == code))
        .unwrap_or(DEFAULT_LANGUAGE)
}

fn query_with_language(search: &str, code: &str) -> String {
    let mut params: Vec<_> = search
        .trim_start_matches('?')
        .split('&')
        .filter(|pair| !pair.is_empty() && *pair != "lang" && !pair.starts_with("lang="))
        .collect();
    let selection = format!("lang={code}");
    params.push(&selection);
    format!("?{}", params.join("&"))
}

#[cfg(target_arch = "wasm32")]
fn current_language() -> usize {
    let search = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    language_index(&search)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
thread_local! {
    static TEST_LANGUAGE: std::cell::Cell<usize> = const { std::cell::Cell::new(DEFAULT_LANGUAGE) };
}

/// What the tree builders of this thread take from the page's address.
#[cfg(all(test, feature = "webgpu-canvas", not(target_arch = "wasm32")))]
pub(super) fn set_test_language(code: &str) {
    let query = format!("?lang={code}");
    TEST_LANGUAGE.set(language_index(&query));
    // For the examples that are files of their own.
    mikui::replace_page_query(&query);
}

#[cfg(not(target_arch = "wasm32"))]
fn current_language() -> usize {
    #[cfg(test)]
    return TEST_LANGUAGE.get();
    #[cfg(not(test))]
    DEFAULT_LANGUAGE
}

fn select_language(index: usize) {
    select_language_with_query(index, str::to_owned);
}

#[cfg(target_arch = "wasm32")]
fn select_language_with_query(index: usize, update: impl FnOnce(&str) -> String) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let location = window.location();
    let search = location.search().unwrap_or_default();
    if index != language_index(&search) {
        // Rebuild the current pane using the same recipe on both renderers.
        // Replace keeps the enclosing comparison and its history in place.
        let query = update(&query_with_language(&search, LANGUAGES[index].code));
        let hash = location.hash().unwrap_or_default();
        let _ = location.replace(&format!("{query}{hash}"));
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn select_language_with_query(_index: usize, _update: impl FnOnce(&str) -> String) {}

fn selector(index: usize, id: &'static str, on_change: impl Fn(usize) + 'static) -> Select {
    Select::new()
        .aria_label("Language")
        .id(id)
        // One group without a heading, as the reference has it.
        .group(
            "",
            LANGUAGES
                .iter()
                .map(|language| SelectOption::new(language.code, language.name)),
        )
        .class("w-36")
        .small(true)
        .selected(index)
        .on_change(on_change)
}

#[cfg(target_arch = "wasm32")]
pub(super) fn language_code() -> &'static str {
    LANGUAGES[current_language()].code
}

pub(super) fn localized<C: Component + 'static>(render: impl FnOnce(&str) -> C) -> View {
    localized_with_query(render, str::to_owned)
}

/// `child` at its own width in the middle of the row, as the page centres it.
pub(super) fn centered(child: impl Component + 'static) -> View {
    View::new()
        .class("w-full flex flex-col items-center")
        .child(child)
}

pub(super) fn localized_with_query<C: Component + 'static>(
    render: impl FnOnce(&str) -> C,
    update_query: impl Fn(&str) -> String + 'static,
) -> View {
    let index = current_language();
    let language = &LANGUAGES[index];
    View::new()
        .class("w-full flex flex-col items-center gap-2")
        .child(selector(index, "language-selector", move |index| {
            select_language_with_query(index, &update_query);
        }))
        .child(
            View::new()
                .class("w-full flex flex-col items-center")
                .direction(language.direction)
                .child(render(language.code)),
        )
}

fn examples(index: usize) -> View {
    use ButtonIconPosition::{End, Start};
    use ButtonSize::{Default, Icon};
    use ButtonVariant::{Destructive, Outline, Secondary};

    let language = &LANGUAGES[index];
    let arrow = match language.direction {
        Direction::Ltr => ARROW_RIGHT,
        Direction::Rtl => ARROW_LEFT,
    };
    let selector = selector(index, "button-language-selector", select_language);
    View::new()
        .class("flex flex-col items-center gap-2")
        .direction(Direction::Ltr)
        .child(selector)
        .child(
            View::new()
                .direction(language.direction)
                .class("flex flex-wrap items-center justify-center gap-2")
                .child(button(language.button, Outline, Default))
                .child(button(language.delete, Destructive, Default))
                .child(with_icon(
                    button(language.submit, Outline, Default),
                    End,
                    arrow,
                ))
                .child(icon_button("Add", Icon, PLUS))
                .child(button(language.loading, Secondary, Default).loading(Start)),
        )
}

pub(super) fn rtl() -> View {
    examples(current_language())
}

#[cfg(all(test, feature = "webgpu-canvas"))]
#[path = "viewer_rtl_noto_tests.rs"]
mod noto_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{
        select::{is_native, selected_value},
        Mikui,
    };
    use mikui_runtime::NodeKind;

    #[cfg(feature = "webgpu-canvas")]
    #[test]
    fn webgpu_label_runs_join_arabic_and_reorder_hebrew() {
        use mikui_text::{CompositeTextSystem, LayoutSpec, TextAlign, TextRenderClass, TextSystem};
        use std::sync::Arc;

        let mut system = CompositeTextSystem::new();
        let lato = system
            .register_sfnt_face(
                Arc::from(&include_bytes!("../fonts/lato/Lato-Regular.ttf")[..]),
                0,
            )
            .unwrap();
        configure_bidi_labels(&mut system, &[lato], &[]).unwrap();
        let spec = LayoutSpec {
            font_id: lato,
            font_size_px: 14.0,
            line_height_px: 20.0,
            ..LayoutSpec::default()
        };
        let arabic = LANGUAGES[1].submit;
        let runs = system.layout(arabic, &spec, None);
        let [run] = runs.as_slice() else {
            panic!("expected one shaped Arabic run")
        };
        let face = system.sfnt_face(run.font_id).unwrap();
        let source: Vec<_> = arabic.chars().collect();
        assert_eq!(run.render_class, TextRenderClass::Slug);
        assert!(run
            .glyphs
            .windows(2)
            .all(|pair| pair[0].cluster >= pair[1].cluster));
        assert!(run.glyphs.iter().any(|glyph| {
            face.glyph_index(source[glyph.cluster as usize])
                .map(u32::from)
                != Some(glyph.glyph_id)
        }));

        let width = 144.0 - 13.0 - 30.0;
        for (locale_index, expected_order) in [(1, 8..15), (2, 8..13)] {
            let label = LANGUAGES[locale_index].name;
            let runs = system.layout(
                label,
                &LayoutSpec {
                    max_lines: Some(1),
                    ..spec.clone()
                },
                Some(width),
            );
            // Lato for the Latin, the space and brackets; a script face between.
            let [before, script, after] = runs.as_slice() else {
                panic!("expected three shaped runs for {label}")
            };
            assert_eq!(before.font_id, lato);
            assert_ne!(script.font_id, lato);
            assert_eq!(after.font_id, lato);
            assert!(runs
                .iter()
                .all(|run| run.render_class == TextRenderClass::Slug));
            // A letter's dots can be glyphs of their own in its cluster.
            let mut visual: Vec<_> = runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .map(|glyph| glyph.cluster)
                .collect();
            visual.dedup();
            let reversed: Vec<_> = visual
                .iter()
                .copied()
                .filter(|cluster| expected_order.contains(cluster))
                .collect();
            assert!(
                reversed.len() > 2 && reversed.windows(2).all(|pair| pair[0] > pair[1]),
                "{label}: {visual:?}"
            );
            assert_eq!(visual.first(), Some(&0));
            assert_eq!(visual.last(), Some(&(label.chars().count() as u32 - 1)));
        }

        let hebrew = LANGUAGES[2].button;
        let intrinsic = system.layout(hebrew, &spec, None);
        let centered = system.layout(
            hebrew,
            &LayoutSpec {
                align: TextAlign::Center,
                max_lines: Some(1),
                ..spec
            },
            Some(160.0),
        );
        let clusters: Vec<_> = centered[0]
            .glyphs
            .iter()
            .map(|glyph| glyph.cluster)
            .collect();
        assert_eq!(clusters, [4, 3, 2, 1, 0]);
        assert_eq!(intrinsic[0].glyphs, centered[0].glyphs);
        assert!(centered[0].origin_x_px > 0.0);
    }

    #[cfg(feature = "webgpu-canvas")]
    #[test]
    fn webgpu_paragraphs_wrap_arabic_and_hebrew_in_visual_order() {
        use mikui_text::{CompositeTextSystem, LayoutSpec, TextAlign, TextRenderClass, TextSystem};
        use std::sync::Arc;
        let mut system = CompositeTextSystem::new();
        let lato = system
            .register_sfnt_face(
                Arc::from(&include_bytes!("../fonts/lato/Lato-Regular.ttf")[..]),
                0,
            )
            .unwrap();
        configure_bidi_labels(&mut system, &[lato], &[]).unwrap();
        let spec = LayoutSpec {
            font_id: lato,
            font_size_px: 14.0,
            line_height_px: 20.0,
            ..LayoutSpec::default()
        };
        let width = 114.0;
        for paragraph in [
            "انقر على نسيت كلمة المرور في صفحة تسجيل الدخول",
            "לחץ על שכחתי סיסמה בעמוד ההתחברות",
        ] {
            let measured = system.layout(paragraph, &spec, Some(width));
            // A line holds a run for each face, on one baseline.
            let lines = |runs: &[mikui_text::LayoutRun]| -> Vec<Vec<mikui_text::LayoutRun>> {
                runs.chunk_by(|a, b| a.line_y_baseline_px == b.line_y_baseline_px)
                    .map(<[_]>::to_vec)
                    .collect()
            };
            let measured_lines = lines(&measured);
            assert!(measured_lines.len() >= 2);
            let painted = system.layout(
                paragraph,
                &LayoutSpec {
                    align: TextAlign::End,
                    max_lines: Some(measured_lines.len()),
                    ..spec.clone()
                },
                Some(width),
            );
            let painted_lines = lines(&painted);
            assert_eq!(measured_lines.len(), painted_lines.len());
            for (index, (input, output)) in measured_lines.iter().zip(&painted_lines).enumerate() {
                assert_eq!(input.len(), output.len());
                for (input, output) in input.iter().zip(output) {
                    assert_eq!(output.render_class, TextRenderClass::Slug);
                    assert_eq!(output.glyphs, input.glyphs);
                    assert_eq!(
                        output.line_y_baseline_px,
                        painted[0].line_y_baseline_px + 20.0 * index as f32
                    );
                }
                let clusters: Vec<_> = output
                    .iter()
                    .flat_map(|run| &run.glyphs)
                    .map(|glyph| glyph.cluster)
                    .collect();
                assert!(clusters.windows(2).all(|pair| pair[0] >= pair[1]));
                let run = output.last().unwrap();
                let end = run.glyphs.last().unwrap();
                assert!((run.origin_x_px + end.x_px + end.x_advance_px - width).abs() < 0.001);
            }
        }
    }

    #[test]
    fn switching_language_preserves_pane_settings() {
        let search = "?component=button&theme=dark&lang=ar&variant=a%20b";
        let next = query_with_language(search, "he");
        assert_eq!(next, "?component=button&theme=dark&variant=a%20b&lang=he");
        assert_eq!(language_index(&next), 2);
        assert_eq!(language_index("?component=button&lang=en"), 0);
        assert_eq!(language_index("?lang=fr"), DEFAULT_LANGUAGE);
        assert_eq!(language_index(""), DEFAULT_LANGUAGE);
    }

    #[test]
    fn each_language_configures_the_shared_select_and_button_direction() {
        for (index, language) in LANGUAGES.iter().enumerate() {
            let app = Mikui::new().child(examples(index));
            let tree = app.tree();
            let mut labels = Vec::new();
            let mut selected = None;
            for node in tree.nodes() {
                match &node.kind {
                    NodeKind::Button(props) => {
                        labels.push(props.label.as_str());
                        assert_eq!(tree.direction(node.id), language.direction);
                    }
                    NodeKind::Custom { type_name, props } if type_name == "select" => {
                        assert_eq!(tree.direction(node.id), Direction::Ltr);
                        assert_eq!(props["label"], "Language");
                        assert!(!is_native(props));
                        selected = selected_value(props);
                    }
                    _ => {}
                }
            }
            assert_eq!(selected, Some(language.code));
            assert_eq!(
                labels,
                [
                    language.button,
                    language.delete,
                    language.submit,
                    "",
                    language.loading
                ]
            );
        }
    }
}
