//! The Console renderer's `Icon` element (#1199): one fallback glyph in one
//! cell, drawn from the same fixture tree the Graphics and Web tests use.
//!
//! The console has a single fixed palette (`color_role_to_crossterm`), with no
//! light and dark variants, so acceptance 3's theme half is proven on Graphics
//! and Web. Here the glyph's foreground is checked against the text at the same
//! place, and a token colour against its role.

use mikui_console::components::{walk_tree, Line, ScrollWindow};
use mikui_core::components::icon::fixture::icon_fixture_tree;
use mikui_core::components::{Icon, IconLabel, Mikui, Text, View};
use mikui_runtime::ColorRole;

fn lines_of(app: &Mikui) -> Vec<Line> {
    let mut lines = Vec::new();
    walk_tree(
        app.tree(),
        &mut lines,
        &mut Vec::new(),
        ScrollWindow::default(),
    );
    lines
}

/// `(text, foreground)` of every content row.
fn rows(lines: &[Line]) -> Vec<(String, Option<ColorRole>)> {
    lines
        .iter()
        .filter_map(|line| match line {
            Line::Body(text) => Some((text.clone(), None)),
            Line::Colored {
                line, foreground, ..
            } => match line.as_ref() {
                Line::Body(text) => Some((text.clone(), *foreground)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

#[test]
fn acceptance_1_the_fixture_tree_shows_each_icons_fallback_glyph_in_one_cell() {
    let lines = lines_of(&icon_fixture_tree());
    let rows = rows(&lines);
    let texts: Vec<_> = rows.iter().map(|(text, _)| text.as_str()).collect();
    assert_eq!(texts, ["Status", "\u{2713}", "x"]);
    for glyph in &texts[1..] {
        assert_eq!(glyph.chars().count(), 1);
    }
}

#[test]
fn acceptance_1_an_icon_without_a_fallback_shows_the_bullet() {
    let svg = mikui_core::components::icon::fixture::CHECK_SVG;
    let app = Mikui::new().child(View::new().child(Icon::svg(svg, IconLabel::Decorative).unwrap()));
    assert_eq!(rows(&lines_of(&app)), [("\u{2022}".to_string(), None)]);
}

#[test]
fn acceptance_3_an_icon_with_no_colour_has_the_foreground_text_has_at_its_place() {
    let svg = mikui_core::components::icon::fixture::CHECK_SVG;
    for class in ["", "text-muted-foreground"] {
        let app = Mikui::new().child(
            View::new()
                .class(class)
                .child(Text::new("label"))
                .child(Icon::svg(svg, IconLabel::Decorative).unwrap()),
        );
        let rows = rows(&lines_of(&app));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].1, rows[1].1, "class {class:?}");
        if !class.is_empty() {
            assert_eq!(rows[1].1, Some(ColorRole::MutedForeground));
        }
    }
}

#[test]
fn acceptance_3_a_token_colour_is_the_role_whatever_the_surrounding_text_is() {
    let app = icon_fixture_tree();
    let rows = rows(&lines_of(&app));
    // The fixture's decorative icon is `Destructive`; its text sibling is not.
    assert_eq!(rows[2].1, Some(ColorRole::Destructive));
    assert_eq!(rows[0].1, None);
}
