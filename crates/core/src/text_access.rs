//! Writes into editors by assistive technology and automation.
//!
//! [`edit_text`] is the one entry point, so that every platform gives the same
//! rules. Such a write is the user's edit: the control's own limits apply, and
//! one changed text is reported once. During a composition it is held, as
//! [`AppTree::hold_user_text`] says. Nothing here prints or returns a text, so
//! a password stays where it is.

use std::cell::Cell;

use mikui_runtime::{AppTree, NodeId, NodeKind, TextFieldKind};

use crate::components::textarea;
use crate::components::view_input::{EditorInput, EditorProjection};
use crate::headless::{TextEditState, TextareaEditState};

/// What a tool asks of an editor. Offsets are bytes, and are clamped to char
/// boundaries of the text. `Debug` never shows a text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextAccess<'a> {
    /// Replace the whole text.
    SetValue(&'a str),
    /// Select from `anchor` to `caret`.
    SetSelection { anchor: usize, caret: usize },
    /// Type over the selection, or insert at the caret.
    ReplaceSelection(&'a str),
}

impl std::fmt::Debug for TextAccess<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SetValue(_) => f.debug_tuple("SetValue").finish_non_exhaustive(),
            Self::SetSelection { anchor, caret } => f
                .debug_struct("SetSelection")
                .field("anchor", anchor)
                .field("caret", caret)
                .finish(),
            Self::ReplaceSelection(_) => f.debug_tuple("ReplaceSelection").finish_non_exhaustive(),
        }
    }
}

/// What a write did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAccessOutcome {
    /// The editor's text or selection changed.
    Changed,
    /// It already was so.
    Unchanged,
    /// The editor composes; the write waits for the end.
    Held,
}

/// Why a write was not made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TextAccessRefusal {
    #[error("the node is not a text editor")]
    NotAnEditor,
    #[error("the editor is disabled")]
    Disabled,
    #[error("the editor is read-only")]
    ReadOnly,
    /// The field's own filter or length limit took nothing.
    #[error("the editor does not accept this text")]
    Rejected,
}

/// What a `TextField` or textarea shows and allows.
pub(crate) struct Editor {
    pub multiline: bool,
    pub disabled: bool,
    pub read_only: bool,
    text: String,
    caret: usize,
    anchor: Option<usize>,
}

impl Editor {
    /// `None` for anything else, a file input too: a platform picker owns it.
    pub(crate) fn read(tree: &AppTree, id: NodeId) -> Option<Self> {
        let node = tree.get(id)?;
        let (multiline, disabled, text, caret, anchor) = match &node.kind {
            NodeKind::TextField(field) if field.kind != TextFieldKind::File => (
                false,
                field.disabled,
                field.value.clone(),
                field.caret,
                field.anchor,
            ),
            NodeKind::Custom { type_name, props } if type_name == "textarea" => {
                let offset = |key: &str| props[key].as_u64().map(|at| at as usize);
                (
                    true,
                    props["disabled"] == true,
                    props["value"].as_str().unwrap_or("").to_owned(),
                    offset("caret").unwrap_or(0),
                    offset("anchor"),
                )
            }
            _ => return None,
        };
        Some(Self {
            multiline,
            disabled: disabled || tree.inherits_disabled(id),
            read_only: node
                .class
                .raw()
                .split_whitespace()
                .any(|token| token == "readonly"),
            text,
            caret,
            anchor,
        })
    }
}

/// The user's write of a whole editor state.
pub(crate) fn write(
    tree: &mut AppTree,
    id: NodeId,
    multiline: bool,
    (text, caret, anchor): (&str, usize, Option<usize>),
) {
    if multiline {
        textarea::edit(tree, id, |state| {
            *state = TextareaEditState::from_parts(text, caret, anchor);
        });
    } else {
        tree.edit_text_field(id, text, caret, anchor);
    }
}

/// The state after `inserted` replaced the selection, or the whole text.
fn replaced(
    multiline: bool,
    (text, caret, anchor): (&str, usize, Option<usize>),
    inserted: &str,
    all: bool,
) -> (String, usize, Option<usize>) {
    macro_rules! replace {
        ($state:ty) => {{
            let mut state = <$state>::from_parts(text, caret, anchor);
            if all {
                state.select_all();
            }
            state.insert_str(inserted);
            (state.text().to_owned(), state.caret(), state.anchor())
        }};
    }
    if multiline {
        replace!(TextareaEditState)
    } else {
        replace!(TextEditState)
    }
}

/// Make `access` on the `TextField` or textarea `id`, as the user's edit.
///
/// Fire what [`AppTree::take_action_report`] returns afterwards, and sync the
/// views, as after a key.
pub fn edit_text(
    tree: &mut AppTree,
    id: NodeId,
    access: TextAccess<'_>,
) -> Result<TextAccessOutcome, TextAccessRefusal> {
    let editor = Editor::read(tree, id).ok_or(TextAccessRefusal::NotAnEditor)?;
    if editor.disabled {
        return Err(TextAccessRefusal::Disabled);
    }
    if editor.read_only && !matches!(access, TextAccess::SetSelection { .. }) {
        return Err(TextAccessRefusal::ReadOnly);
    }
    let composing = tree.is_composing(id);
    let before = tree
        .pending_text(id)
        .unwrap_or((editor.text, editor.caret, editor.anchor));
    let made = if composing {
        TextAccessOutcome::Held
    } else {
        TextAccessOutcome::Changed
    };
    let state = (before.0.as_str(), before.1, before.2);
    let next = match access {
        TextAccess::SetSelection { anchor, caret } => {
            // `from_parts` clamps; only a textarea's keeps line breaks.
            let text = before.0.as_str();
            if editor.multiline {
                let state = TextareaEditState::from_parts(text, caret, Some(anchor));
                (before.0.clone(), state.caret(), state.anchor())
            } else {
                let state = TextEditState::from_parts(text, caret, Some(anchor));
                (before.0.clone(), state.caret(), state.anchor())
            }
        }
        TextAccess::SetValue(text) | TextAccess::ReplaceSelection(text) => {
            let all = matches!(access, TextAccess::SetValue(_));
            let next = replaced(editor.multiline, state, text, all);
            if all && next.0 == before.0 {
                return Ok(TextAccessOutcome::Unchanged);
            }
            // A control with rules of its own, such as a one-time code.
            let taken = Cell::new(true);
            let input = EditorInput::Replace {
                range: all.then_some((0, before.0.len())),
                text,
                taken: &taken,
            };
            if EditorProjection::edit(tree, id, input) {
                if !taken.get() {
                    return Err(TextAccessRefusal::Rejected);
                }
                let now = tree.pending_text(id).or_else(|| {
                    Editor::read(tree, id).map(|now| (now.text, now.caret, now.anchor))
                });
                return Ok(match now {
                    Some(now) if now == before => TextAccessOutcome::Unchanged,
                    _ => made,
                });
            }
            next
        }
    };
    if next == before {
        return Ok(TextAccessOutcome::Unchanged);
    }
    let next = (next.0.as_str(), next.1, next.2);
    if composing {
        tree.hold_user_text(id, next.0, next.1, next.2);
    } else {
        write(tree, id, editor.multiline, next);
    }
    Ok(made)
}
