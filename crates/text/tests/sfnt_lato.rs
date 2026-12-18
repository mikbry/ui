//! #381: the narrow SFNT decoder reads the licensed Lato fixture
//! `examples/shadcn-parity`'s WebGPU canvas pane registers in place of
//! Abel, and resolves every glyph that pane's fixture text actually
//! renders — `A`-`Z`, `a`-`z`, `0`-`9`, space, `.`, `@`, `-`, and `·`
//! (U+00B7, "3 members · 2 pending invites") — to a real, **simple**
//! `glyf` outline.
//!
//! That last point is the regression this test exists to catch: the
//! decoder rejects composite glyphs ([`SfntError::CompositeGlyph`]), and
//! `mikui-graphics`'s Slug render path (`slug_text.rs`) swallows that error
//! with `.ok()` rather than panicking — a composite glyph in the showcase
//! set would silently render as a *blank*, not a build failure. Lato was
//! chosen over the issue's example faces (Inter, Geist) specifically
//! because, unlike them, every glyph below decodes as simple — see
//! `fixtures/lato/PROVENANCE.md`'s "Why Lato, not Inter/Geist".

use std::sync::Arc;

use mikui_text::{OutlineCommand, SfntFace};

const LATO: &[u8] = include_bytes!("fixtures/lato/Lato-Regular.ttf");
/// #434: the second registered weight the wgpu canvas pane's
/// `font-semibold`/`font-bold` rendering picks for. Same upstream family
/// and build shape as `LATO` (see `fixtures/lato/PROVENANCE.md`), so it
/// gets the identical simple-outline guarantee below.
const LATO_BOLD: &[u8] = include_bytes!("fixtures/lato/Lato-Bold.ttf");
/// #434: the third registered weight — shadcn's buttons always render at
/// `font-medium` (500) regardless of class, so the themed `Button`/`Badge`
/// label style needs its own face distinct from both Regular and Bold.
/// Same upstream family/build shape as `LATO`/`LATO_BOLD`.
const LATO_MEDIUM: &[u8] = include_bytes!("fixtures/lato/Lato-Medium.ttf");

fn face() -> SfntFace {
    SfntFace::parse(Arc::from(LATO.to_vec().into_boxed_slice()), 0).expect("Lato decodes")
}

fn bold_face() -> SfntFace {
    SfntFace::parse(Arc::from(LATO_BOLD.to_vec().into_boxed_slice()), 0).expect("Lato-Bold decodes")
}

fn medium_face() -> SfntFace {
    SfntFace::parse(Arc::from(LATO_MEDIUM.to_vec().into_boxed_slice()), 0)
        .expect("Lato-Medium decodes")
}

/// The exact character set `examples/shadcn-parity`'s `card()`/`buttons()`/
/// `inputs()`/`scroll_area()` fixture text uses (see that crate's `lib.rs`).
fn canvas_pane_showcase_set() -> impl Iterator<Item = char> {
    ('A'..='Z')
        .chain('a'..='z')
        .chain('0'..='9')
        .chain([' ', '.', '@', '-', '·'])
}

#[test]
fn decodes_face_header_and_metrics() {
    let face = face();
    assert_eq!(face.units_per_em(), 2000);
    assert_eq!(face.family_name(), Some("Lato"));
    let metrics = face.metrics();
    assert_eq!(metrics.units_per_em, 2000);
}

#[test]
fn maps_canvas_pane_showcase_set_to_simple_glyf_outlines() {
    let face = face();
    for ch in canvas_pane_showcase_set() {
        let gid = face
            .glyph_index(ch)
            .unwrap_or_else(|| panic!("Lato should map {ch:?}"));
        let outline = face
            .glyph_outline(gid)
            .unwrap_or_else(|e| panic!("Lato glyph {ch:?} (id {gid}) must decode, got {e}"));
        // A composite glyph would have failed to decode above (the decoder
        // has no composite-glyph fallback); every non-space printable glyph
        // must also carry at least one real contour, not an empty outline.
        if ch != ' ' {
            let has_contour = outline
                .commands
                .iter()
                .any(|c| matches!(c, OutlineCommand::MoveTo { .. }));
            assert!(has_contour, "Lato glyph {ch:?} (id {gid}) has no contour");
        }
    }
}

#[test]
fn rejects_unmapped_character() {
    let face = face();
    assert_eq!(face.glyph_index('中'), None);
}

#[test]
fn bold_decodes_face_header_and_metrics() {
    let face = bold_face();
    assert_eq!(face.units_per_em(), 2000);
    assert_eq!(face.family_name(), Some("Lato"));
}

#[test]
fn bold_maps_canvas_pane_showcase_set_to_simple_glyf_outlines() {
    let face = bold_face();
    for ch in canvas_pane_showcase_set() {
        let gid = face
            .glyph_index(ch)
            .unwrap_or_else(|| panic!("Lato-Bold should map {ch:?}"));
        let outline = face
            .glyph_outline(gid)
            .unwrap_or_else(|e| panic!("Lato-Bold glyph {ch:?} (id {gid}) must decode, got {e}"));
        if ch != ' ' {
            let has_contour = outline
                .commands
                .iter()
                .any(|c| matches!(c, OutlineCommand::MoveTo { .. }));
            assert!(
                has_contour,
                "Lato-Bold glyph {ch:?} (id {gid}) has no contour"
            );
        }
    }
}

#[test]
fn medium_decodes_face_header_and_metrics() {
    let face = medium_face();
    assert_eq!(face.units_per_em(), 2000);
    assert_eq!(face.family_name(), Some("Lato"));
}

#[test]
fn medium_maps_canvas_pane_showcase_set_to_simple_glyf_outlines() {
    let face = medium_face();
    for ch in canvas_pane_showcase_set() {
        let gid = face
            .glyph_index(ch)
            .unwrap_or_else(|| panic!("Lato-Medium should map {ch:?}"));
        let outline = face
            .glyph_outline(gid)
            .unwrap_or_else(|e| panic!("Lato-Medium glyph {ch:?} (id {gid}) must decode, got {e}"));
        if ch != ' ' {
            let has_contour = outline
                .commands
                .iter()
                .any(|c| matches!(c, OutlineCommand::MoveTo { .. }));
            assert!(
                has_contour,
                "Lato-Medium glyph {ch:?} (id {gid}) has no contour"
            );
        }
    }
}
