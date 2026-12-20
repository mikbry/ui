//! An application turns SVG source into an `Icon` through the `mikui-svg`
//! helper (#1250), and the data `mikui-core` builds itself (the fixture and
//! status icons, with no SVG text) is bit for bit what the former SVG sources
//! parsed to.
//!
//! `mikui-core` and `mikui-runtime` are dev-dependencies of this test only;
//! `mikui-svg` does not depend on `mikui-core`.

use mikui_core::components::icon::fixture::{check_document, cross_document};
use mikui_core::components::{Icon, IconLabel, Mikui};
use mikui_runtime::{status_document, IconDocument, IconImage, NodeKind};
use mikui_svg::{icon_document, parse_svg, Document, SvgError};

// The exact sources `mikui-core` embedded before #1250
// (`crates/core/src/components/icon.rs` on `origin/main`).
const CHECK_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#;
const CROSS_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18M6 6l12 12"/></svg>"#;
const STATUS_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="8" fill="currentColor"/></svg>"#;
const STATUS_HALO_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="12" fill="currentColor" opacity="0.35"/><circle cx="12" cy="12" r="8" fill="currentColor"/></svg>"#;

/// Equal as data, and equal bit for bit (`0.0` and `-0.0` differ, floats are
/// compared by their bits), which `Document`'s own `PartialEq` is not.
fn assert_same_bits(built: Document, parsed: Document, what: &str) {
    assert_eq!(built, parsed, "{what}");
    assert_eq!(
        IconDocument::new(built),
        IconDocument::new(parsed),
        "{what}: bit for bit"
    );
}

#[test]
fn acceptance_2_an_application_turns_svg_source_into_an_icon_and_lowers_it() {
    let document = icon_document(CHECK_SVG).expect("the source is in the subset");
    let app = Mikui::new().child(
        Icon::from_document(document.clone(), IconLabel::Named("Saved".into()))
            .size(24)
            .fallback('\u{2713}'),
    );
    let tree = app.tree();
    let root = tree.get(tree.root()).unwrap();
    let NodeKind::Icon(icon) = &tree.get(root.children[0]).unwrap().kind else {
        panic!("expected an Icon element")
    };
    assert_eq!(icon.image, IconImage::Document(document.into()));
    assert_eq!(icon.size, 24);
    assert_eq!(icon.label, IconLabel::Named("Saved".into()));
}

#[test]
fn the_helper_rejects_a_source_outside_the_subset_so_no_icon_is_built() {
    let script = r#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
    assert!(matches!(
        icon_document(script),
        Err(SvgError::UnsupportedElement(name)) if name == "script"
    ));
    assert!(matches!(icon_document("not xml"), Err(SvgError::Xml(_))));
}

#[test]
fn the_fixture_check_and_cross_documents_are_what_the_former_sources_parsed_to() {
    assert_same_bits(
        check_document(),
        parse_svg(CHECK_SVG).unwrap(),
        "check mark",
    );
    assert_same_bits(cross_document(), parse_svg(CROSS_SVG).unwrap(), "cross");
}

#[test]
fn the_status_documents_are_what_the_former_sources_parsed_to() {
    assert_same_bits(
        status_document(false),
        parse_svg(STATUS_SVG).unwrap(),
        "status icon",
    );
    assert_same_bits(
        status_document(true),
        parse_svg(STATUS_HALO_SVG).unwrap(),
        "status icon with halo",
    );
}
