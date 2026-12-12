use mikui_console::components::{walk_tree, Line, ScrollWindow};
use mikui_core::components::{tooltip, Mikui, Tooltip};
use mikui_core::geometry::{Point, Rect, Size};
use mikui_core::headless::TooltipState;
use std::time::Duration;

#[test]
fn controlled_tooltip_projects_focus_and_dismissal_without_a_selectable() {
    let mut app = Mikui::new().child(Tooltip::new("Help"));
    let id = app.tree().get(app.tree().root()).unwrap().children[0];
    let anchor = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 1.0));
    let mut state = TooltipState::with_delays(Duration::from_secs(1), Duration::from_secs(1));
    for focused in [false, true, false] {
        state.set_focused(focused);
        tooltip::update(app.tree_mut(), id, &state, anchor);
        let mut lines = Vec::new();
        let mut selectable = Vec::new();
        walk_tree(
            app.tree(),
            &mut lines,
            &mut selectable,
            ScrollWindow::default(),
        );
        assert!(selectable.is_empty());
        assert_eq!(
            lines,
            if focused {
                vec![Line::Muted("Help".into())]
            } else {
                vec![]
            }
        );
    }
}
