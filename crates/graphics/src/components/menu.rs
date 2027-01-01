//! `menu_rows` — paint for a composed menu (`Dropdown`/`Select`/
//! `Combobox`), built entirely from [`super::panel`]/[`super::label`]
//! (#271 acceptance criterion #1: no bespoke layering/dismissal code
//! lives here — this module paints only, same split `popover`/`tooltip`
//! already use).
//!
//! **Placement** is unchanged: a composed menu is a popover, so callers
//! use [`super::popover_rect`] (or [`mikui_core::overlay::place_anchored`]
//! directly, for a bare anchor point) exactly as `popover` itself does —
//! nothing menu-specific about where it goes. **Open/closed** and
//! **dismissal** are the caller's `mikui_core::headless::Dropdown`/
//! `Select`/`Combobox` plus [`super::overlay_binding::OverlayBinding`] —
//! see that module's own doc.
//!
//! [`MenuRow`] carries only paint-time facts; the caller derives them
//! from its own headless state (`items()`, `is_item_disabled()`,
//! `selected_index()`, and — `Select` only — `is_value()`) each frame.
//! This module has no opinion on where a row's `label`/`disabled`/
//! `highlighted`/`committed` came from, or on `Combobox`'s own query
//! filtering — a caller filters its rows down to whatever's actually
//! navigable (`Combobox::is_item_visible`) before calling [`menu_rows`];
//! this function never second-guesses which rows it was handed.

use crate::scene::{Quad, Scene};
use crate::theme::WgpuTheme;
use crate::types::{CornerRadii, Point, Rect, Size};

use super::{label, panel};

/// One row's paint-time facts — see the module doc for where a caller
/// derives them.
pub struct MenuRow<'a> {
    pub label: &'a str,
    /// Dimmed text, no highlight fill even if `highlighted` is also set
    /// (matches `MenuList`'s own skip-disabled navigation: a disabled
    /// row is never actually the keyboard highlight in practice, but
    /// this function stays defensive rather than assuming its caller
    /// never passes both).
    pub disabled: bool,
    /// The headless state's own keyboard highlight
    /// (`MenuList::selected_index`) — not necessarily the committed
    /// value.
    pub highlighted: bool,
    /// The committed value (`Select::is_value`) — always `false` for
    /// `Dropdown`, which has no persisted selection of its own.
    pub committed: bool,
}

/// The committed-value marker's side length — small enough to sit in the
/// row's left gutter without crowding the label, square so
/// `CornerRadii::all(side / 2.0)` renders it as a dot.
const COMMITTED_MARKER_SIDE: f32 = 6.0;

pub(crate) fn menu_row_height(theme: &WgpuTheme) -> f32 {
    theme.body_style().line_height_px + 8.0
}

/// Paints a composed menu's panel chrome, an optional `query` line above
/// the rows (`Combobox` only — `None` for `Dropdown`/`Select`, which have
/// no typed filter), plus one row per `rows` entry, at `rect` (place it
/// first with [`super::popover_rect`]). `rows` is whatever the caller has
/// already filtered down to the navigable set
/// (`Combobox::is_item_visible`); this function paints exactly the rows
/// it's handed, in order, nothing more. A highlighted row gets an
/// `accent` fill behind it and `accent_foreground` text; a disabled
/// row's label is dimmed instead, even if also highlighted; a committed
/// row (`Select`) gets a small leading dot in its left gutter — a filled
/// quad, not a `✓` glyph, since the bitmap text lane
/// (`tessellation::tessellate_text`, the default when the `slug` feature
/// is off) has no entry for `U+2713` in its curated glyph table and would
/// silently substitute the unrelated hollow-box `FALLBACK_GLYPH`
/// instead. Returns the padded content rect actually used, same contract
/// as [`super::panel`]/[`super::popover`] — callers that need to know the
/// menu's real painted height (e.g. to react to the row count changing)
/// read it from here rather than recomputing it themselves.
pub fn menu_rows(
    scene: &mut Scene,
    rect: Rect,
    query: Option<&str>,
    rows: &[MenuRow],
    theme: &WgpuTheme,
) -> Rect {
    let content = panel(scene, rect, theme.panel_compact());
    let body_style = theme.body_style();
    let row_height = menu_row_height(theme);

    let query_height = if query.is_some() { row_height } else { 0.0 };
    if let Some(query) = query {
        label(
            scene,
            Rect::new(
                Point::new(content.origin.x + 8.0, content.origin.y + 4.0),
                Size::new(
                    (content.size.width - 16.0).max(0.0),
                    body_style.line_height_px,
                ),
            ),
            query,
            body_style,
        );
    }

    for (index, row) in rows.iter().enumerate() {
        let row_rect = Rect::new(
            Point::new(
                content.origin.x,
                content.origin.y + query_height + row_height * index as f32,
            ),
            Size::new(content.size.width, row_height),
        );

        let highlighted = row.highlighted && !row.disabled;
        if highlighted {
            scene.quad(Quad {
                rect: row_rect,
                fill: theme.tokens.accent,
                corner_radii: CornerRadii::all(4.0),
                stroke: None,
            });
        }

        let color = if row.disabled {
            theme.tokens.muted_foreground.with_alpha(0.5)
        } else if highlighted {
            theme.tokens.accent_foreground
        } else {
            body_style.color
        };

        if row.committed {
            scene.quad(Quad {
                rect: Rect::new(
                    Point::new(
                        row_rect.origin.x + 2.0,
                        row_rect.origin.y + (row_height - COMMITTED_MARKER_SIDE) / 2.0,
                    ),
                    Size::new(COMMITTED_MARKER_SIDE, COMMITTED_MARKER_SIDE),
                ),
                fill: color,
                corner_radii: CornerRadii::all(COMMITTED_MARKER_SIDE / 2.0),
                stroke: None,
            });
        }

        label(
            scene,
            Rect::new(
                Point::new(row_rect.origin.x + 12.0, row_rect.origin.y + 4.0),
                Size::new(
                    (row_rect.size.width - 20.0).max(0.0),
                    body_style.line_height_px,
                ),
            ),
            row.label,
            crate::types::TextStyle {
                color,
                ..body_style
            },
        );
    }

    Rect::new(
        content.origin,
        Size::new(
            content.size.width,
            query_height + row_height * rows.len() as f32,
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Primitive;
    use crate::types::{Point as P, Size as S};

    fn rect() -> Rect {
        Rect::new(P::new(20.0, 20.0), S::new(160.0, 120.0))
    }

    fn rows() -> Vec<MenuRow<'static>> {
        vec![
            MenuRow {
                label: "First",
                disabled: false,
                highlighted: false,
                committed: false,
            },
            MenuRow {
                label: "Second",
                disabled: true,
                highlighted: false,
                committed: false,
            },
            MenuRow {
                label: "Third",
                disabled: false,
                highlighted: true,
                committed: true,
            },
        ]
    }

    #[test]
    fn menu_rows_paints_panel_chrome_and_one_label_per_row() {
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let rows = rows();
        menu_rows(&mut scene, rect(), None, &rows, &theme);

        let text_count = scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Text(_)))
            .count();
        assert_eq!(text_count, rows.len());
        assert!(scene
            .primitives
            .iter()
            .any(|p| matches!(p, Primitive::Shadow(_))));
    }

    #[test]
    fn highlighted_row_gets_an_accent_quad_behind_it() {
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        menu_rows(&mut scene, rect(), None, &rows(), &theme);

        let accent_quads = scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(q) if q.fill == theme.tokens.accent))
            .count();
        assert_eq!(
            accent_quads, 1,
            "exactly the one highlighted, non-disabled row gets the accent fill"
        );
    }

    #[test]
    fn disabled_row_text_differs_from_a_normal_rows_even_when_also_highlighted() {
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let rows = vec![
            MenuRow {
                label: "Normal",
                disabled: false,
                highlighted: false,
                committed: false,
            },
            MenuRow {
                label: "Disabled",
                disabled: true,
                highlighted: true, // defensively still dimmed, not accented
                committed: false,
            },
        ];
        menu_rows(&mut scene, rect(), None, &rows, &theme);

        let colors: Vec<_> = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t) => Some(t.style.color),
                _ => None,
            })
            .collect();
        assert_eq!(colors.len(), 2);
        assert_ne!(
            colors[0], colors[1],
            "a disabled row's text must look different from a normal row's"
        );
        assert!(
            scene
                .primitives
                .iter()
                .all(|p| !matches!(p, Primitive::Quad(q) if q.fill == theme.tokens.accent)),
            "a disabled row must never get the accent highlight fill, even if `highlighted` is set"
        );
    }

    #[test]
    fn committed_row_gets_a_small_marker_quad_distinct_from_the_highlight_fill() {
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let rows = vec![
            MenuRow {
                label: "Not committed",
                disabled: false,
                highlighted: false,
                committed: false,
            },
            MenuRow {
                label: "Large",
                disabled: false,
                highlighted: false,
                committed: true,
            },
        ];
        menu_rows(&mut scene, rect(), None, &rows, &theme);

        // Label text is never mutated by `committed` — the marker is its
        // own primitive (#271 review: a `✓` glyph would silently fall
        // back to the bitmap lane's unrelated hollow-box placeholder).
        let labels: Vec<_> = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t) => Some(t.content.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            labels,
            vec!["Not committed".to_string(), "Large".to_string()]
        );

        let marker_quads = scene
            .primitives
            .iter()
            .filter(
                |p| matches!(p, Primitive::Quad(q) if q.rect.size.width == COMMITTED_MARKER_SIDE),
            )
            .count();
        assert_eq!(
            marker_quads, 1,
            "exactly the one committed row gets the small marker quad"
        );
    }

    #[test]
    fn query_line_paints_above_the_rows_and_grows_the_returned_rect() {
        let theme = WgpuTheme::default();
        let mut without_scene = Scene::new(Size::new(400.0, 300.0));
        let without = menu_rows(&mut without_scene, rect(), None, &rows(), &theme);

        let mut with_scene = Scene::new(Size::new(400.0, 300.0));
        let with = menu_rows(&mut with_scene, rect(), Some("ap"), &rows(), &theme);

        assert!(
            with.size.height > without.size.height,
            "the query line adds its own row of height on top of the menu rows"
        );
        assert!(with_scene.primitives.iter().any(|p| matches!(
            p,
            Primitive::Text(t) if t.content == "ap"
        )));
    }

    #[test]
    fn returned_rect_height_grows_with_the_row_count() {
        let theme = WgpuTheme::default();
        let mut one_row_scene = Scene::new(Size::new(400.0, 300.0));
        let one = menu_rows(&mut one_row_scene, rect(), None, &rows()[..1], &theme);
        let mut three_row_scene = Scene::new(Size::new(400.0, 300.0));
        let three = menu_rows(&mut three_row_scene, rect(), None, &rows(), &theme);
        assert!(three.size.height > one.size.height);
    }
}
