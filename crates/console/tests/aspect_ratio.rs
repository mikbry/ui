use mikui_console::components::{walk_tree_with_width, Line, ScrollWindow};
use mikui_console::prelude::{AspectRatio, Button, Text, View};
use mikui_core::components::Mikui;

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
        let mut lines = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            app.tree(),
            &mut lines,
            &mut selectables,
            ScrollWindow::default(),
            80,
        );
        assert_eq!(lines.len(), rows);
        assert_eq!(selectables.len(), 1);
        assert!(matches!(lines[2], Line::Button(0)));
        assert!(matches!(&lines[0], Line::Body(s) if s.len() == 20));
        assert!(matches!(lines.last().unwrap(), Line::Body(s) if s.len() == 20));
    }
}

#[test]
fn narrower_terminal_and_hidden_frame_do_not_keep_stale_geometry() {
    let app = Mikui::new()
        .child(AspectRatio::new().child(Text::new("Fits")))
        .child(View::new().class("hidden").child(AspectRatio::new()));
    for columns in [20, 10, 0] {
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
        assert!(selectables.is_empty());
    }
}
