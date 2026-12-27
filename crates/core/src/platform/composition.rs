use mikui_runtime::AppTree;

use super::CompositionEvent;
use crate::text_access::{write, Editor};

/// Apply `event` to the focused `TextField` or textarea, as an input method
/// does: open the composition, put the composing text in place of the
/// selection it started with, and end or cancel it. Returns whether the editor
/// took it. Fire what [`AppTree::take_action_report`] returns afterwards.
///
/// Only the [`TestPlatform`](super::TestPlatform) sends these events today.
pub fn apply_composition(tree: &mut AppTree, event: &CompositionEvent) -> bool {
    let Some(id) = tree.focused_text_field() else {
        return false;
    };
    let (text, cursor) = match event {
        CompositionEvent::Update { text, selection } => {
            (text, selection.map_or(text.len(), |(_, cursor)| cursor))
        }
        CompositionEvent::Commit(text) => (text, text.len()),
        CompositionEvent::Cancel => return tree.cancel_text_composition(id),
    };
    let Some(editor) = Editor::read(tree, id) else {
        return false;
    };
    // An editor that takes no input opens none; one already open still ends.
    if (editor.disabled || editor.read_only) && !tree.is_composing(id) {
        return false;
    }
    tree.begin_text_composition(id);
    let Some((start, caret, anchor)) = tree.text_composition_start(id) else {
        return false;
    };
    let anchor = anchor.unwrap_or(caret);
    let single = |text: &str| {
        if editor.multiline {
            text.to_owned()
        } else {
            text.replace(['\r', '\n'], "")
        }
    };
    let mut cursor = cursor.min(text.len());
    while !text.is_char_boundary(cursor) {
        cursor -= 1;
    }
    let from = caret.min(anchor);
    let shown = [&start[..from], &single(text), &start[caret.max(anchor)..]].concat();
    let caret = from + single(&text[..cursor]).len();
    write(tree, id, editor.multiline, (&shown, caret, None));
    if matches!(event, CompositionEvent::Commit(_)) {
        tree.end_text_composition(id);
    }
    true
}
