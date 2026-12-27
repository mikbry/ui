//! What is said of a text editor. A password's secret ends here: what the hosts
//! get of it is one bullet for each char.

use std::ops::Range;

use mikui_core::text_access::{EditorState, ShownText};
use mikui_runtime::{AppTree, NodeId};

const BULLET: char = '•';

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))] // The hosts' text interfaces read it.
pub(in crate::app) struct EditorText {
    pub(in crate::app) multiline: bool,
    pub(in crate::app) writable: bool,
    pub(in crate::app) password: bool,
    /// The committed text as shown.
    pub(in crate::app) text: String,
    /// The selected part and the end of it that moves, in bytes of `text`.
    pub(in crate::app) selection: Range<usize>,
    pub(in crate::app) caret: usize,
    /// Moves with each new password, as bullets of equal length compare equal.
    /// 0 for a text that can be read.
    pub(in crate::app) changes: u64,
}

impl EditorText {
    pub(super) fn new(tree: &AppTree, id: NodeId, state: EditorState) -> Self {
        let (password, text, unit) = match state.value {
            ShownText::Text(text) => (false, text, 1),
            ShownText::Password { characters } => {
                let bullets = std::iter::repeat_n(BULLET, characters).collect();
                (true, bullets, BULLET.len_utf8())
            }
        };
        Self {
            multiline: state.multiline,
            writable: !state.disabled && !state.read_only,
            password,
            text,
            selection: state.selection.start * unit..state.selection.end * unit,
            caret: state.caret * unit,
            changes: if password {
                tree.text_field_changes(id)
            } else {
                0
            },
        }
    }
}
