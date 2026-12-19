use super::{Line, RowStyle};
use crate::terminal_text::{cluster_width, column_width, fit_to_columns, graphemes};
use mikui_runtime::conversation::{
    BubbleVariant, ConversationSlot as Slot, MarkerVariant, MessageAlign,
};
use mikui_runtime::{AppTree, Node};

fn clean(text: &str) -> String {
    text.replace(char::is_control, " ")
}

pub(super) fn label(text: &str, width: usize) -> String {
    // Buttons have two extra columns of indentation and "[ … ]" chrome.
    let text = clean(text);
    fit_to_columns(&text, width.saturating_sub(6).min(column_width(&text)))
}

fn context(tree: &AppTree, node: &Node) -> Option<Slot> {
    let mut parent = node.parent;
    while let Some(n) = parent.and_then(|id| tree.get(id)) {
        match n.class.conversation()? {
            Slot::AttachmentContent | Slot::BubbleGroup | Slot::Bubble(_, MessageAlign::Start) => {
                parent = n.parent
            }
            slot => return Some(slot),
        }
    }
    None
}

pub(super) fn lines(
    tree: &AppTree,
    node: &Node,
    text: &str,
    width: usize,
    style: RowStyle,
    out: &mut Vec<Line>,
) {
    let width = if width == usize::MAX {
        80
    } else {
        width.min(u16::MAX as usize)
    };
    if width == 0 {
        return;
    }
    let parent = context(tree, node);
    let slot = node.class.conversation();
    let end = match slot {
        Some(Slot::BubbleReactions(_, align)) => align == MessageAlign::End,
        _ => matches!(
            parent,
            Some(
                Slot::Message(MessageAlign::End)
                    | Slot::MessageContent(MessageAlign::End)
                    | Slot::Bubble(_, MessageAlign::End)
            )
        ),
    };
    let value = match (slot, parent) {
        (Some(Slot::MarkerContent), Some(Slot::Marker(MarkerVariant::Separator))) => {
            format!("── {text} ──")
        }
        (Some(Slot::MarkerContent), Some(Slot::Marker(MarkerVariant::Border))) => {
            format!("{text} ──")
        }
        (Some(Slot::BubbleContent(BubbleVariant::Destructive)), _) => format!("! {text}"),
        (Some(Slot::BubbleContent(BubbleVariant::Ghost)), _) => text.to_owned(),
        (Some(Slot::BubbleContent(_)), _) => format!("› {text}"),
        (Some(Slot::BubbleReactions(..)), _) => format!("({text})"),
        (Some(Slot::AttachmentTitle), Some(Slot::Attachment(state, ..))) => {
            format!("[{}] {text}", state.as_str())
        }
        (Some(Slot::MessageAvatar | Slot::AttachmentMedia { .. }), _) => format!("[{text}]"),
        _ => text.to_owned(),
    };
    let muted = matches!(
        slot,
        Some(
            Slot::MessageHeader
                | Slot::MessageFooter
                | Slot::AttachmentDescription
                | Slot::BubbleReactions(..)
        )
    );
    let mut emit = |mut line: String, used: usize| {
        if end {
            line.insert_str(0, &" ".repeat(width - used));
        }
        out.push(style.apply(if muted {
            Line::Muted(line)
        } else {
            Line::Body(line)
        }));
    };
    // Wrap before ScrollArea pagination so continuation lines and actions
    // have real, distinct rows. Never split a combining sequence or ZWJ.
    for paragraph in value.split('\n') {
        let mut row = String::new();
        let mut used = 0;
        for cluster in graphemes(&clean(paragraph)) {
            let cells = cluster_width(cluster);
            if used + cells > width && used > 0 {
                emit(std::mem::take(&mut row), used);
                used = 0;
            }
            if cells > width {
                row.push('…');
                used += 1;
            } else {
                row.push_str(cluster);
                used += cells;
            }
        }
        emit(row, used);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{walk_tree_with_width, ScrollWindow, Selectable};
    use mikui_core::components::{Attachment, Bubble, Button, Message, Mikui, ScrollArea};

    #[test]
    fn narrow_rows_preserve_graphemes_and_never_emit_controls() {
        let text = "👩‍💻e\u{301}漢".repeat(12);
        let app = Mikui::new().child(
            Message::new()
                .align(MessageAlign::End)
                .child(Bubble::new(format!("{text}\x1b\t")).variant(BubbleVariant::Ghost)),
        );
        for width in [0, 1, 2, 5, 13, 36, usize::MAX] {
            let mut rows = vec![];
            let mut controls = vec![];
            walk_tree_with_width(
                app.tree(),
                &mut rows,
                &mut controls,
                ScrollWindow::default(),
                width,
            );
            assert!(controls.is_empty());
            let mut joined = String::new();
            for row in rows {
                let Line::Body(s) = row else { panic!() };
                assert!(column_width(&s) <= width);
                assert!(!s.chars().any(char::is_control));
                joined.push_str(s.trim());
            }
            if width >= 2 {
                assert_eq!(joined, text);
            }
        }
    }

    /// An attachment's icon media is its fallback glyph in one compact row,
    /// in the icon's colour, with no spacer.
    #[test]
    fn an_attachment_icon_is_a_compact_row_without_a_spacer() {
        use mikui_core::components::{icon::fixture::CHECK_SVG, Icon, IconLabel};
        let app = Mikui::new().child(
            Attachment::new("Report").icon(
                Icon::svg(CHECK_SVG, IconLabel::Decorative)
                    .unwrap()
                    .size(16),
            ),
        );
        let mut lines = vec![];
        let mut controls = vec![];
        walk_tree_with_width(
            app.tree(),
            &mut lines,
            &mut controls,
            ScrollWindow::default(),
            36,
        );
        assert!(!lines.contains(&Line::Spacer), "{lines:?}");
        assert!(
            matches!(&lines[0], Line::Body(s) if s.starts_with('[') && s.ends_with(']')),
            "{lines:?}"
        );
    }

    #[test]
    fn pagination_exposes_only_enabled_actions_on_their_own_page() {
        let app = Mikui::new().child(
            ScrollArea::new().child(
                Attachment::new("Report")
                    .on_open(|| {})
                    .action(Button::new("Save").on_press(|| {}))
                    .action(Button::new("Remove").disabled(true).on_press(|| panic!())),
            ),
        );
        for (page, expected) in [
            (0, None),
            (1, Some("Open Report")),
            (2, Some("Save")),
            (3, None),
        ] {
            let mut lines = vec![];
            let mut controls = vec![];
            walk_tree_with_width(
                app.tree(),
                &mut lines,
                &mut controls,
                ScrollWindow {
                    page,
                    page_lines: 1,
                    ..ScrollWindow::default()
                },
                36,
            );
            assert_eq!(controls.len(), usize::from(expected.is_some()));
            assert_eq!(controls.first().map(Selectable::label), expected);
            if let Some(Selectable::Button(button)) = controls.first() {
                assert!(matches!(lines[0], Line::Button(0)));
                assert!(app
                    .tree()
                    .actions()
                    .fire(button.on_press.unwrap())
                    .is_dirty());
            }
        }
        let mut lines = vec![];
        let mut controls = vec![];
        walk_tree_with_width(
            app.tree(),
            &mut lines,
            &mut controls,
            ScrollWindow::default(),
            5,
        );
        assert!(controls.is_empty());
        assert_eq!(label("東京🇺🇸abc", 11), "東京…");
    }
}
