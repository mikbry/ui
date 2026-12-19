//! Colour snapshot (issue #1242).
//!
//! Pins every resolved colour reachable from public API: the shadcn
//! `ColorTokens` palettes, the whole `WgpuTheme` (light and dark), the result
//! of every public style method on it (including the blend-space variants, at
//! both `BlendSpace` values and several backdrops), the high-contrast themes,
//! and the sRGB transfer functions over all 256 byte values. Every `f32` is printed with `{:?}`
//! (shortest round-trip), so the comparison is exact, byte for byte.
//!
//! Why: #1242 moves the colour code (Oklch, transfer functions, oklch->sRGB,
//! contrast, blend space) into its own crate. That move must not change any
//! value, and this test, written against public API that survives the move,
//! is the proof.
//!
//! Regenerate with `MIKUI_UPDATE_COLOUR_SNAPSHOT=1 cargo test -p mikui-graphics
//! --test colour_snapshot`. A regenerated golden in a move PR means a colour
//! changed: that is a bug in the move, not a snapshot to refresh.
//!
//! The dump is identical with default features and `--no-default-features`
//! (both are tested against the same golden).

use mikui_graphics::theme::{
    BadgeSize, BadgeVariant, ButtonSize, ButtonVariant, TextVariant, ToastVariant, WgpuTheme,
};
use mikui_graphics::types::{linear_to_srgb, srgb_to_linear, Color};
use mikui_graphics::BlendSpace;
use std::fmt::Debug;
use std::fmt::Write as _;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/colours.txt");

const BUTTON_VARIANTS: [ButtonVariant; 6] = [
    ButtonVariant::Default,
    ButtonVariant::Destructive,
    ButtonVariant::Outline,
    ButtonVariant::Secondary,
    ButtonVariant::Ghost,
    ButtonVariant::Link,
];
const BUTTON_SIZES: [ButtonSize; 4] = [
    ButtonSize::Default,
    ButtonSize::Sm,
    ButtonSize::Lg,
    ButtonSize::Icon,
];
const BADGE_VARIANTS: [BadgeVariant; 6] = [
    BadgeVariant::Default,
    BadgeVariant::Destructive,
    BadgeVariant::Outline,
    BadgeVariant::Secondary,
    BadgeVariant::Ghost,
    BadgeVariant::Link,
];
const BADGE_SIZES: [BadgeSize; 2] = [BadgeSize::Default, BadgeSize::Sm];
const TOAST_VARIANTS: [ToastVariant; 4] = [
    ToastVariant::Info,
    ToastVariant::Success,
    ToastVariant::Warning,
    ToastVariant::Destructive,
];
const TEXT_VARIANTS: [TextVariant; 5] = [
    TextVariant::Heading,
    TextVariant::Subheading,
    TextVariant::Body,
    TextVariant::Muted,
    TextVariant::Caption,
];
const BLEND_SPACES: [BlendSpace; 2] = [BlendSpace::Linear, BlendSpace::SrgbDirect];
const BACKDROPS: [Color; 4] = [
    Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    },
    Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    },
    Color {
        r: 0.5,
        g: 0.5,
        b: 0.5,
        a: 1.0,
    },
    Color {
        r: 0.2,
        g: 0.4,
        b: 0.8,
        a: 0.5,
    },
];
const VIEWPORT_WIDTHS: [f32; 2] = [320.0, 1280.0];

struct Doc {
    out: String,
    sections: usize,
}

impl Doc {
    fn section(&mut self, header: &str, value: &dyn Debug) {
        self.sections += 1;
        writeln!(self.out, "== {header}").unwrap();
        writeln!(self.out, "{value:#?}").unwrap();
    }
}

fn theme_sections(doc: &mut Doc, name: &str, theme: &WgpuTheme) {
    doc.section(&format!("{name} WgpuTheme"), theme);
    doc.section(&format!("{name} panel_compact"), &theme.panel_compact());
    doc.section(&format!("{name} title_style"), &theme.title_style());
    doc.section(&format!("{name} body_style"), &theme.body_style());
    doc.section(&format!("{name} panel_style"), &theme.panel_style());
    doc.section(
        &format!("{name} glass_panel_style"),
        &theme.glass_panel_style(),
    );
    doc.section(&format!("{name} card"), &theme.card());
    doc.section(&format!("{name} card_elevated"), &theme.card_elevated());
    doc.section(&format!("{name} image"), &theme.image());
    doc.section(
        &format!("{name} scroll_area_container"),
        &theme.scroll_area_container(),
    );
    doc.section(&format!("{name} card_selected"), &theme.card_selected());
    doc.section(&format!("{name} slider"), &theme.slider());
    doc.section(&format!("{name} toggle"), &theme.toggle());
    doc.section(&format!("{name} checkbox"), &theme.checkbox());
    doc.section(&format!("{name} radio_group"), &theme.radio_group());
    doc.section(
        &format!("{name} segmented_select"),
        &theme.segmented_select(),
    );
    doc.section(&format!("{name} tabs_list"), &theme.tabs_list());
    doc.section(&format!("{name} select_list"), &theme.select_list());
    doc.section(&format!("{name} progress_bar"), &theme.progress_bar());
    doc.section(&format!("{name} counter_chip"), &theme.counter_chip());
    doc.section(&format!("{name} dialog"), &theme.dialog());
    doc.section(&format!("{name} scrollbar"), &theme.scrollbar());
    doc.section(&format!("{name} swatch"), &theme.swatch());
    doc.section(&format!("{name} tooltip_style"), &theme.tooltip_style());

    for active in [true, false] {
        doc.section(&format!("{name} input({active})"), &theme.input(active));
        doc.section(
            &format!("{name} input_invalid({active})"),
            &theme.input_invalid(active),
        );
        for w in VIEWPORT_WIDTHS {
            doc.section(
                &format!("{name} input_for_viewport({active}, {w:?})"),
                &theme.input_for_viewport(active, w),
            );
            doc.section(
                &format!("{name} input_invalid_for_viewport({active}, {w:?})"),
                &theme.input_invalid_for_viewport(active, w),
            );
        }
        for bs in BLEND_SPACES {
            for (bi, backdrop) in BACKDROPS.iter().enumerate() {
                doc.section(
                    &format!("{name} input_and_blend_space({active}, {bs:?}, backdrop {bi})"),
                    &theme.input_and_blend_space(active, bs, *backdrop),
                );
                for w in VIEWPORT_WIDTHS {
                    doc.section(
                        &format!(
                            "{name} input_for_viewport_and_blend_space({active}, {w:?}, {bs:?}, backdrop {bi})"
                        ),
                        &theme.input_for_viewport_and_blend_space(active, w, bs, *backdrop),
                    );
                    doc.section(
                        &format!(
                            "{name} input_invalid_for_viewport_and_blend_space({active}, {w:?}, {bs:?}, backdrop {bi})"
                        ),
                        &theme
                            .input_invalid_for_viewport_and_blend_space(active, w, bs, *backdrop),
                    );
                }
            }
        }
    }

    for v in BUTTON_VARIANTS {
        for s in BUTTON_SIZES {
            doc.section(
                &format!("{name} button_style({v:?}, {s:?})"),
                &theme.button_style(v, s),
            );
            for bs in BLEND_SPACES {
                for (bi, backdrop) in BACKDROPS.iter().enumerate() {
                    doc.section(
                        &format!(
                            "{name} button_style_for_blend_space({v:?}, {s:?}, {bs:?}, backdrop {bi})"
                        ),
                        &theme.button_style_for_blend_space(v, s, bs, *backdrop),
                    );
                }
            }
        }
    }
    for v in BADGE_VARIANTS {
        for s in BADGE_SIZES {
            doc.section(
                &format!("{name} badge_style({v:?}, {s:?})"),
                &theme.badge_style(v, s),
            );
        }
    }
    for v in TOAST_VARIANTS {
        doc.section(&format!("{name} toast_style({v:?})"), &theme.toast_style(v));
    }
    for v in TEXT_VARIANTS {
        doc.section(&format!("{name} text_style({v:?})"), &theme.text_style(v));
        doc.section(
            &format!("{name} text_style_active({v:?})"),
            &theme.text_style_active(v),
        );
    }
}

fn build_document() -> (String, usize) {
    let mut doc = Doc {
        out: String::new(),
        sections: 0,
    };
    doc.section("light ColorTokens", &mikui_style::ColorTokens::light());
    doc.section("dark ColorTokens", &mikui_style::ColorTokens::dark());
    theme_sections(&mut doc, "light", &WgpuTheme::light());
    theme_sections(&mut doc, "dark", &WgpuTheme::dark());
    doc.section(
        "light WgpuTheme with_high_contrast",
        &WgpuTheme::light().with_high_contrast(),
    );
    doc.section(
        "dark WgpuTheme with_high_contrast",
        &WgpuTheme::dark().with_high_contrast(),
    );
    doc.sections += 1;
    writeln!(
        doc.out,
        "== transfer functions (byte, srgb_to_linear, linear_to_srgb)"
    )
    .unwrap();
    for i in 0..=255u32 {
        let x = i as f32 / 255.0;
        writeln!(
            doc.out,
            "{i} {:?} {:?}",
            srgb_to_linear(x),
            linear_to_srgb(x)
        )
        .unwrap();
    }
    (doc.out, doc.sections)
}

#[test]
fn colours_match_golden() {
    let (actual, sections) = build_document();
    if std::env::var("MIKUI_UPDATE_COLOUR_SNAPSHOT").as_deref() == Ok("1") {
        std::fs::write(GOLDEN, &actual).expect("write golden");
        eprintln!("wrote {GOLDEN}: {sections} sections");
        return;
    }
    let golden =
        std::fs::read_to_string(GOLDEN).expect("read golden (see module docs to generate)");
    if golden == actual {
        return;
    }
    let (mut g, mut a) = (golden.lines(), actual.lines());
    let mut n = 1;
    loop {
        match (g.next(), a.next()) {
            (Some(x), Some(y)) if x == y => n += 1,
            (x, y) => panic!(
                "colour snapshot differs at line {n}:\n  golden: {x:?}\n  actual: {y:?}\n\
                 a colour changed; see the module docs before regenerating"
            ),
        }
    }
}
