use mikui_console::components::{walk_tree, walk_tree_with_width, Line, ScrollWindow};
use mikui_console::prelude::{AspectRatio, Button, Text, View};
use mikui_core::components::Mikui;

#[test]
fn unknown_width_ratio_uses_finite_fallback_through_public_walker() {
    for (width, height, rows) in [(16, 9, 23), (1, 1, 40), (9, 16, 72)] {
        let app = Mikui::new().child(
            View::new().child(
                AspectRatio::new()
                    .ratio(width, height)
                    .child(View::new().child(Text::new("Preview")))
                    .child(Button::new("Play").on_press(|| {})),
            ),
        );
        let mut lines = Vec::new();
        let mut selectables = Vec::new();
        let stats = walk_tree(
            app.tree(),
            &mut lines,
            &mut selectables,
            ScrollWindow::default(),
        );
        assert_eq!(stats.term_width, usize::MAX);
        assert_eq!(lines.len(), rows);
        assert_eq!(selectables.len(), 1);
        assert!(matches!(&lines[0], Line::Body(s) if s.trim_end() == "Preview" && s.len() == 80));
        assert!(matches!(lines[2], Line::Button(0)));
        assert!(
            matches!(lines.last().unwrap(), Line::Body(s) if s.len() == 80 && s.trim().is_empty())
        );
    }
}

#[test]
fn constrained_ratio_reserves_terminal_cells_and_preserves_controls() {
    for (width, height, rows) in [(16, 9, 6), (1, 1, 10), (9, 16, 18)] {
        let app = Mikui::new().child(
            View::new().class("max-w-40").child(
                AspectRatio::new()
                    .ratio(width, height)
                    .child(Text::new("Preview"))
                    .child(Button::new("Play").on_press(|| {})),
            ),
        );
        for columns in [None, Some(80), Some(160)] {
            let mut lines = Vec::new();
            let mut selectables = Vec::new();
            if let Some(columns) = columns {
                walk_tree_with_width(
                    app.tree(),
                    &mut lines,
                    &mut selectables,
                    ScrollWindow::default(),
                    columns,
                );
            } else {
                walk_tree(
                    app.tree(),
                    &mut lines,
                    &mut selectables,
                    ScrollWindow::default(),
                );
            }
            assert_eq!(lines.len(), rows);
            assert_eq!(selectables.len(), 1);
            assert!(matches!(lines[2], Line::Button(0)));
            assert!(matches!(&lines[0], Line::Body(s) if s.len() == 20));
            assert!(matches!(lines.last().unwrap(), Line::Body(s) if s.len() == 20));
        }
    }
}

#[test]
fn narrower_terminal_and_hidden_frame_do_not_keep_stale_geometry() {
    let app = Mikui::new()
        .child(AspectRatio::new().child(Text::new("Fits")))
        .child(View::new().class("hidden").child(AspectRatio::new()));
    for columns in [120, 20, 10, 0] {
        let mut lines = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut lines,
            &mut selectables,
            ScrollWindow::default(),
            columns,
        );
        assert_eq!(lines.len(), if columns == 0 { 40 } else { columns / 2 });
        let expected_width = if columns == 0 { 80 } else { columns };
        assert!(matches!(&lines[0], Line::Body(s) if s.len() == expected_width));
        assert!(selectables.is_empty());
    }
}

#[test]
fn rtl_text_aligns_to_the_twenty_column_frame_on_an_eighty_column_terminal() {
    use mikui_runtime::Direction::{Ltr, Rtl};
    let app = Mikui::new().child(
        View::new().direction(Rtl).class("max-w-40").child(
            AspectRatio::new()
                .child(Text::new("界 12"))
                .child(View::new().direction(Ltr).child(Text::new("INV"))),
        ),
    );
    let mut lines = Vec::new();
    walk_tree_with_width(
        app.tree(),
        &mut lines,
        &mut Vec::new(),
        ScrollWindow::default(),
        80,
    );
    assert_eq!(lines[0], Line::Body(format!("{}界 12", " ".repeat(15))));
    assert_eq!(lines[2], Line::Body(format!("INV{}", " ".repeat(17))));
}
