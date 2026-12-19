//! Stroked icon files (#1198): `stroke-linecap`, `stroke-linejoin` and
//! `currentColor`.

use mikui_vector2d::{LineCap, LineJoin};
use mikui_vector2d_svg::{parse_svg, Paint, SvgError};

const NS: &str = r#"xmlns="http://www.w3.org/2000/svg""#;

#[test]
fn acceptance_1_round_stroked_icon_with_current_color_parses() {
    let xml = format!(
        r#"<svg {NS} width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#
    );
    let doc = parse_svg(&xml).unwrap();
    assert_eq!(doc.shapes.len(), 2);
    for shape in &doc.shapes {
        assert_eq!(shape.fill, None);
        let (stroke, paint) = shape.stroke.as_ref().expect("stroked");
        assert_eq!(stroke.cap, LineCap::Round);
        assert_eq!(stroke.join, LineJoin::Round);
        assert_eq!(stroke.width_px, 2.0);
        assert_eq!(*paint, Paint::CurrentColor { opacity: 1.0 });
    }
}

#[test]
fn acceptance_1_caps_and_joins_inherit_through_groups_and_can_be_overridden() {
    let xml = format!(
        r#"<svg {NS} stroke="currentColor" fill="none"><g stroke-linecap="square" stroke-linejoin="bevel"><path d="M0 0 L5 5"/><path d="M0 0 L5 5" stroke-linecap="round" stroke-linejoin="miter"/></g><path d="M0 0 L5 5"/></svg>"#
    );
    let doc = parse_svg(&xml).unwrap();
    let got: Vec<_> = doc
        .shapes
        .iter()
        .map(|s| {
            let (st, _) = s.stroke.as_ref().unwrap();
            (st.cap, st.join)
        })
        .collect();
    assert_eq!(
        got,
        [
            (LineCap::Square, LineJoin::Bevel),
            (LineCap::Round, LineJoin::Miter),
            (LineCap::Butt, LineJoin::Miter),
        ]
    );
}

#[test]
fn acceptance_1_current_color_fill_and_accumulated_opacity() {
    let xml = format!(
        r#"<svg {NS}><g opacity=".5"><rect width="4" height="4" fill="currentColor" opacity=".5"/></g></svg>"#
    );
    let doc = parse_svg(&xml).unwrap();
    assert_eq!(
        doc.shapes[0].fill,
        Some(Paint::CurrentColor { opacity: 0.25 })
    );
}

#[test]
fn acceptance_2_cap_values_parse() {
    for (value, expected) in [
        ("butt", LineCap::Butt),
        ("round", LineCap::Round),
        ("square", LineCap::Square),
    ] {
        let xml = format!(
            r##"<svg {NS}><path d="M0 0 L5 5" stroke="#000" stroke-linecap="{value}"/></svg>"##
        );
        let doc = parse_svg(&xml).unwrap();
        assert_eq!(doc.shapes[0].stroke.as_ref().unwrap().0.cap, expected);
    }
}

#[test]
fn acceptance_2_join_values_parse() {
    for (value, expected) in [
        ("miter", LineJoin::Miter),
        ("round", LineJoin::Round),
        ("bevel", LineJoin::Bevel),
    ] {
        let xml = format!(
            r##"<svg {NS}><path d="M0 0 L5 5" stroke="#000" stroke-linejoin="{value}"/></svg>"##
        );
        let doc = parse_svg(&xml).unwrap();
        assert_eq!(doc.shapes[0].stroke.as_ref().unwrap().0.join, expected);
    }
}

#[test]
fn acceptance_3_attributes_outside_the_subset_are_still_unsupported() {
    let xml =
        format!(r##"<svg {NS}><path d="M0 0 L5 5" stroke="#000" stroke-miterlimit="4"/></svg>"##);
    assert_eq!(
        parse_svg(&xml).unwrap_err(),
        SvgError::UnsupportedAttribute {
            element: "path".into(),
            attr: "stroke-miterlimit".into()
        }
    );
    let xml = format!(r#"<svg {NS} class="x"><path d="M0 0 L5 5"/></svg>"#);
    assert_eq!(
        parse_svg(&xml).unwrap_err(),
        SvgError::UnsupportedAttribute {
            element: "svg".into(),
            attr: "class".into()
        }
    );
    let xml = format!(r#"<svg {NS} color="red"><path d="M0 0 L5 5"/></svg>"#);
    assert!(matches!(
        parse_svg(&xml).unwrap_err(),
        SvgError::UnsupportedAttribute { attr, .. } if attr == "color"
    ));
}

#[test]
fn acceptance_3_bad_cap_and_join_values_are_typed_errors() {
    for (attr, value) in [
        ("stroke-linecap", "pointy"),
        ("stroke-linecap", "inherit"),
        ("stroke-linecap", ""),
        ("stroke-linejoin", "miter-clip"),
        ("stroke-linejoin", "arcs"),
        ("stroke-linejoin", "butt"),
    ] {
        let xml =
            format!(r##"<svg {NS}><path d="M0 0 L5 5" stroke="#000" {attr}="{value}"/></svg>"##);
        match parse_svg(&xml).unwrap_err() {
            SvgError::InvalidValue {
                element, attr: a, ..
            } => {
                assert_eq!(element, "path");
                assert_eq!(a, attr);
            }
            other => panic!("`{attr}=\"{value}\"`: unexpected {other:?}"),
        }
    }
}
