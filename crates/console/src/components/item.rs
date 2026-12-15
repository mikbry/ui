use super::{Line, RowStyle};
use crate::terminal_text::{clip_to_columns, graphemes};

// No blank spacer between each part of an Item. Prefer word boundaries,
// falling back to whole graphemes for words wider than the terminal.
pub(super) fn push_text(
    layout: &mut Vec<Line>,
    text: &str,
    width: usize,
    kind: fn(String) -> Line,
    style: RowStyle,
) {
    let width = width.max(1);
    for mut rest in text.lines() {
        while !rest.is_empty() {
            let prefix = clip_to_columns(rest, width);
            if prefix.is_empty() {
                // A wide grapheme cannot fit a one-cell viewport.
                rest = &rest[graphemes(rest).next().unwrap().len()..];
                layout.push(style.apply(kind("…".into())));
                continue;
            }
            let mut end = prefix.len();
            if end < rest.len() && !rest[end..].starts_with(char::is_whitespace) {
                if let Some(space) = prefix.rfind(' ').filter(|&i| i > 0) {
                    end = space;
                }
            }
            layout.push(style.apply(kind(style.align_start(rest[..end].trim_end(), width))));
            rest = rest[end..].trim_start();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{walk_tree_with_width, ScrollWindow};
    use mikui_core::components::{Button, Item, ItemGroup, Mikui};

    #[test]
    fn compact_rows_wrap_and_only_live_actions_are_selectable() {
        let app = Mikui::new().child(
            ItemGroup::new()
                .item(Item::new("One two three").action(Button::new("Go").on_press(|| {})))
                .item(
                    Item::new("静かな")
                        .action(Button::new("Wait").disabled(true).on_press(|| panic!())),
                ),
        );
        let mut lines = vec![];
        let mut controls = vec![];
        walk_tree_with_width(
            app.tree(),
            &mut lines,
            &mut controls,
            ScrollWindow::default(),
            8,
        );
        assert_eq!(lines[0], Line::Heading("One two".into()));
        assert_eq!(lines[1], Line::Heading("three".into()));
        assert_eq!(lines[2], Line::Button(0));
        assert_eq!(lines[3], Line::Separator);
        assert_eq!(lines[4], Line::Heading("静かな".into()));
        assert_eq!(controls.len(), 1);
        assert_eq!(controls[0].label(), "Go");
        assert!(controls[0].on_activate().is_some());
        assert!(!lines.contains(&Line::Spacer));
    }
}
