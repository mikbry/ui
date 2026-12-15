use mikui_runtime::{access_semantics, Node};

use super::{dim_if_transparent, display_width, fit_to_width, Line};

pub(super) fn line(node: &Node, props: &serde_json::Value, width: usize, opacity: f32) -> Line {
    let disabled = access_semantics(node).disabled;
    dim_if_transparent(
        Line::Body(plain_text(props, width)),
        if disabled { 0.5 } else { opacity },
    )
}

pub(super) fn plain_text(props: &serde_json::Value, width: usize) -> String {
    let state = mikui_core::components::progress::model(props);
    let name = mikui_core::headless::progress_name(props["a11y"]["name"].as_str());
    let status = state.status();
    // Drop the bar before sacrificing the value on narrow terminals.
    let room = width.saturating_sub(display_width(&status) + 1);
    let name = fit_to_width(name, room.min(display_width(name)));
    let cells = room.saturating_sub(display_width(&name) + 3).min(20);
    if cells >= 3 {
        let bar = if let Some(fraction) = state.fraction() {
            let filled = (fraction * cells as f32).round() as usize;
            format!("{}{}", "█".repeat(filled), "░".repeat(cells - filled))
        } else {
            format!("{:·^cells$}", "…")
        };
        format!("{name} [{bar}] {status}")
    } else if name.is_empty() {
        fit_to_width(&status, width.min(display_width(&status)))
    } else {
        format!("{name} {status}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{walk_tree_with_width, ScrollWindow};
    use mikui_core::components::{Mikui, Progress};

    #[test]
    fn status_text_uses_the_normalized_range() {
        let blank = serde_json::json!({"value": 50, "a11y": {"name": "  "}});
        assert_eq!(plain_text(&blank, 12), "Progress 50%");
        for (value, expected) in [
            (Some(-0.0), "Copy 0%"),
            (Some(0.0), "Copy 0%"),
            (Some(-1.0), "Copy 0%"),
            (Some(1.0), "Copy 25%"),
            (Some(5.0), "Copy 100%"),
            (None, "Copy In progress"),
        ] {
            let props = serde_json::json!({"value": value, "max": 4, "a11y": {"name": "Copy"}});
            assert_eq!(plain_text(&props, expected.len()), expected);
        }
    }

    #[test]
    fn status_rows_are_inert_and_keep_the_value_on_narrow_terminals() {
        let app = Mikui::new()
            .child(Progress::new("Copy").max(4.0).value(1.0))
            .child(Progress::new("検索").disabled(true));
        for width in [0, 4, 12, 24, 80, usize::MAX] {
            let mut rows = vec![];
            let mut selectables = vec![];
            walk_tree_with_width(
                app.tree(),
                &mut rows,
                &mut selectables,
                ScrollWindow::default(),
                width,
            );
            assert!(selectables.is_empty());
            let [Line::Body(copy), Line::Dimmed(search)] = rows.as_slice() else {
                panic!()
            };
            let Line::Body(search) = search.as_ref() else {
                panic!()
            };
            assert!(display_width(copy) <= width && display_width(search) <= width);
            if width >= 4 {
                assert!(copy.ends_with("25%"));
            }
            if width >= 12 {
                assert!(search.ends_with("In progress"));
            }
            if width >= 80 {
                assert_eq!(copy, "Copy [█████░░░░░░░░░░░░░░░] 25%");
                assert!(search.starts_with("検索 [···") && search.contains('…'));
            }
        }
    }
}
