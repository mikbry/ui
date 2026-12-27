//! Cut: delete a selection only after the clipboard holds it.

use std::cell::RefCell;
use std::rc::Rc;

use mikui_runtime::{AppTree, NodeId, NodeKind, TextFieldKind};

use super::{Platform, PlatformError};
use crate::components::{text_field::fire_action_reports, textarea, Mikui};
use crate::headless::{TextEditState, TextareaEditState};
use crate::text_access::editor_state;

/// How a Cut that reached the clipboard ended.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CutOutcome {
    /// The clipboard was written and the selection deleted.
    Cut,
    /// The write failed. Nothing was deleted.
    WriteFailed(PlatformError),
    /// The clipboard was written, but the focused field is no longer as it
    /// was, or a composition has begun. Nothing was deleted.
    FieldChanged,
    /// The clipboard was written, but the field became read-only meanwhile.
    ReadOnly,
}

/// Cut the selection of the focused `TextField` or `Textarea`.
///
/// Returns `false`, writing nothing and never calling `done`, when there is
/// nothing to cut: no focused editor or selection, a password, disabled or
/// read-only field, or a composition in progress. A host may compose without opening one
/// in the tree, so `composing` says whether there is one; it is asked again
/// when the write completes.
///
/// Otherwise the selection is deleted only when the write succeeds and the
/// field is still the same node of the same tree, with the same value, caret
/// and anchor, and not composing. `done` reports the
/// outcome, possibly before this returns. Do not hold a borrow of `core` here.
pub fn cut_focused_selection(
    core: &Rc<RefCell<Mikui>>,
    platform: &mut dyn Platform,
    composing: impl Fn() -> bool + 'static,
    done: impl FnOnce(CutOutcome) + 'static,
) -> bool {
    if composing() {
        return false;
    }
    let taken = {
        let core = core.borrow();
        focused_editor(core.tree()).and_then(|editor| {
            // Asked only here: one that turns read-only later is reported.
            if editor_state(core.tree(), editor.field)?.read_only {
                return None;
            }
            let text = editor.cut_text()?;
            Some((editor, text, core.tree().identity()))
        })
    };
    let Some((editor, text, tree)) = taken else {
        return false;
    };
    let core = Rc::clone(core);
    platform.clipboard_write(
        &text,
        Box::new(move |result| {
            let outcome = match result {
                // Ids and values can repeat in another tree.
                Ok(()) if composing() || !tree.ptr_eq(&core.borrow().tree().identity()) => {
                    CutOutcome::FieldChanged
                }
                Ok(()) => editor.delete_selection_if_unchanged(&core),
                Err(error) => CutOutcome::WriteFailed(error),
            };
            done(outcome);
        }),
    );
    true
}

/// The focused editor as it was when Cut began.
#[derive(PartialEq)]
struct Editor {
    field: NodeId,
    multiline: bool,
    value: String,
    caret: usize,
    anchor: Option<usize>,
}

/// The focused field whose text may go to the clipboard and be removed.
fn focused_editor(tree: &AppTree) -> Option<Editor> {
    let field = tree.focused_text_field()?;
    if tree.inherits_disabled(field) || tree.is_composing(field) {
        return None;
    }
    match &tree.get(field)?.kind {
        NodeKind::TextField(props) if !props.disabled && props.kind != TextFieldKind::Password => {
            Some(Editor {
                field,
                multiline: false,
                value: props.value.clone(),
                caret: props.caret,
                anchor: props.anchor,
            })
        }
        NodeKind::Custom { type_name, props } if type_name == "textarea" => {
            if props["disabled"].as_bool().unwrap_or(false) {
                return None;
            }
            Some(Editor {
                field,
                multiline: true,
                value: props["value"].as_str().unwrap_or("").to_string(),
                caret: props["caret"].as_u64().unwrap_or(0) as usize,
                anchor: props["anchor"].as_u64().map(|anchor| anchor as usize),
            })
        }
        _ => None,
    }
}

impl Editor {
    /// What the cut will remove, which can be more than what is selected.
    fn cut_text(&self) -> Option<String> {
        if self.multiline {
            TextareaEditState::from_parts(self.value.clone(), self.caret, self.anchor).cut()
        } else {
            TextEditState::from_parts(self.value.clone(), self.caret, self.anchor).cut()
        }
    }

    fn delete_selection_if_unchanged(&self, core: &RefCell<Mikui>) -> CutOutcome {
        let outcome = self.delete_selection(core);
        // After the borrow above, so the field's handler may borrow `core`.
        fire_action_reports(core);
        outcome
    }

    fn delete_selection(&self, core: &RefCell<Mikui>) -> CutOutcome {
        let mut core = core.borrow_mut();
        if focused_editor(core.tree()).as_ref() != Some(self) {
            return CutOutcome::FieldChanged;
        }
        let tree = core.tree_mut();
        let written = if self.multiline {
            let mut state =
                TextareaEditState::from_parts(self.value.clone(), self.caret, self.anchor);
            state.cut();
            textarea::edit(tree, self.field, |current| *current = state)
        } else {
            let mut state = TextEditState::from_parts(self.value.clone(), self.caret, self.anchor);
            state.cut();
            // Refused for a read-only field.
            tree.edit_text_field(self.field, state.text(), state.caret(), state.anchor())
        };
        if written {
            CutOutcome::Cut
        } else {
            CutOutcome::ReadOnly
        }
    }
}
