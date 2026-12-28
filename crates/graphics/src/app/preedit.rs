//! The marked text of an input method on this host. A `TextField` keeps it
//! outside its value; a textarea composes in the tree, as on the canvas. The
//! tree holds an open composition for both, so that a program's write waits
//! (ADR 0026).

use std::sync::Weak;

use mikui_core::headless::TextareaEditState;
use mikui_runtime::{AppTree, NodeId, NodeKind};

use super::WgpuApp;
use crate::text_edit::TextEditState;
use crate::walker::Composing;

/// Value, caret and anchor of a field.
type FieldState = (String, usize, Option<usize>);

pub(super) struct TextFieldPreedit {
    pub(super) node: NodeId,
    /// The tree that holds the composition.
    pub(super) tree: Weak<()>,
    /// Whether that tree opened one: a read-only field takes none.
    pub(super) composing: bool,
    /// The textarea's side, and `None` for a field: `base`, `state` and
    /// `show_caret` are a field's only.
    pub(super) area: Option<AreaPreedit>,
    /// The field under the marked text. Only a user's edit moves it.
    pub(super) base: Option<FieldState>,
    pub(super) state: TextEditState,
    pub(super) show_caret: bool,
    pub(super) visible: bool,
    /// Hidden by an update to nothing, not by an end: the turn's end keeps it.
    pub(super) emptied: bool,
}

pub(super) struct AreaPreedit {
    /// What this host last wrote. Anything else is a user's edit.
    written: AreaState,
    /// What to underline.
    pub(super) mark: Composing,
}

/// Value, caret and anchor of a textarea.
pub(super) type AreaState = (String, usize, Option<usize>);

/// What a textarea shows, on char boundaries. `None` for anything else.
pub(super) fn area_state(tree: &AppTree, node: NodeId) -> Option<AreaState> {
    let NodeKind::Custom { type_name, props } = &tree.get(node)?.kind else {
        return None;
    };
    if type_name != "textarea" {
        return None;
    }
    let offset = |key: &str| props[key].as_u64().map(|at| at as usize);
    let state = TextareaEditState::from_parts(
        props["value"].as_str().unwrap_or(""),
        offset("caret").unwrap_or(0),
        offset("anchor"),
    );
    Some((state.text().to_owned(), state.caret(), state.anchor()))
}

/// The user's edit of a textarea. While composing, it reports nothing.
pub(super) fn write_area(
    tree: &mut AppTree,
    node: NodeId,
    (text, caret, anchor): (&str, usize, Option<usize>),
) {
    mikui_core::components::textarea::edit(tree, node, |state| {
        *state = TextareaEditState::from_parts(text, caret, anchor);
    });
}

/// Close a composition whose marked text is dropped without a commit: nothing
/// of it is kept, unless the user has edited under it since.
fn close_area(tree: &mut AppTree, node: NodeId, written: &AreaState) {
    if area_state(tree, node).as_ref() == Some(written) {
        tree.cancel_text_composition(node);
    } else {
        tree.end_text_composition(node);
    }
}

/// What the tree commits on an explicit confirm: the text and caret on screen,
/// while something is marked.
fn shown_edit(state: &TextEditState) -> Option<(&str, usize, Option<usize>)> {
    state
        .composing()
        .filter(|(start, end)| start != end)
        .map(|_| (state.text(), state.caret(), state.anchor()))
}

fn field_state(tree: &AppTree, node: NodeId) -> Option<FieldState> {
    match &tree.get(node)?.kind {
        NodeKind::TextField(field) => Some((field.value.clone(), field.caret, field.anchor)),
        _ => None,
    }
}

impl WgpuApp {
    /// Whether the marked text still belongs to `node`: its composition is open
    /// and nothing but a program's held write has touched what is under it.
    pub(super) fn preedit_holds(&self, node: NodeId) -> bool {
        let (Some(preedit), Some(core)) = (&self.preedit, &self.core) else {
            return false;
        };
        let core = core.borrow();
        let tree = core.tree();
        preedit.node == node
            && preedit.tree.ptr_eq(&tree.identity())
            // A program that confirms or cancels closes it.
            && (!preedit.composing || tree.is_composing(node))
            && match &preedit.area {
                Some(area) => area_state(tree, node).as_ref() == Some(&area.written),
                None => field_state(tree, node) == preedit.base,
            }
    }

    /// Show `state` as the marked text of `node`, and tell the tree. `previous`
    /// is the marked text that this one replaces.
    pub(super) fn show_preedit(
        &mut self,
        node: NodeId,
        previous: Option<TextFieldPreedit>,
        state: TextEditState,
        show_caret: bool,
    ) {
        let Some(core) = &self.core else { return };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let (owner, composing, base) = match previous {
            Some(preedit) => (preedit.tree, preedit.composing, preedit.base),
            None => {
                tree.begin_text_composition(node);
                (
                    tree.identity(),
                    tree.is_composing(node),
                    field_state(tree, node),
                )
            }
        };
        // A read-only field took no composition, so it shows what it holds.
        // The input method composes all the same, so the guards stay.
        let (state, show_caret) = match &base {
            Some((value, caret, anchor)) if !composing => {
                (TextEditState::from_parts(value, *caret, *anchor), true)
            }
            _ => (state, show_caret),
        };
        tree.set_text_composition_preedit(node, shown_edit(&state));
        self.preedit = Some(TextFieldPreedit {
            node,
            tree: owner,
            composing,
            area: None,
            base,
            state,
            show_caret,
            visible: true,
            emptied: false,
        });
    }

    /// Record the composing text that a textarea now holds in the tree.
    pub(super) fn show_area_preedit(&mut self, mark: Composing) {
        let Some(core) = &self.core else { return };
        let core = core.borrow();
        let tree = core.tree();
        let Some(written) = area_state(tree, mark.node) else {
            return;
        };
        let composing = tree.is_composing(mark.node);
        // A read-only area took no text: there is nothing to underline. The
        // input method is composing all the same, so the guards stay.
        let mark = if composing {
            mark
        } else {
            Composing {
                range: (written.1, written.1),
                selection: None,
                show_caret: true,
                ..mark
            }
        };
        self.preedit = Some(TextFieldPreedit {
            node: mark.node,
            tree: tree.identity(),
            composing,
            area: Some(AreaPreedit { written, mark }),
            base: None,
            state: TextEditState::new(""),
            show_caret: true,
            visible: true,
            emptied: false,
        });
    }

    /// Keep the composition open while nothing is marked: a commit may follow.
    pub(super) fn hide_preedit(&mut self) -> bool {
        let (Some(preedit), Some(core)) = (&mut self.preedit, &self.core) else {
            return false;
        };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        match &mut preedit.area {
            // The text of the start is shown, and the commit goes there.
            Some(area) => {
                let start = tree
                    .text_composition_start(preedit.node)
                    .map(|(text, caret, anchor)| (text.to_owned(), caret, anchor));
                if let Some((text, caret, anchor)) = start {
                    write_area(tree, preedit.node, (&text, caret, anchor));
                    area.written = (text, caret, anchor);
                }
            }
            None => {
                tree.set_text_composition_preedit(preedit.node, None);
            }
        }
        std::mem::replace(&mut preedit.visible, false)
    }

    /// Close the composition of a marked text that was taken off the host: a
    /// textarea's is cancelled. No report is fired here.
    pub(super) fn end_composition(&mut self, preedit: &TextFieldPreedit) {
        let Some(core) = &self.core else { return };
        if !preedit.composing {
            return;
        }
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let written = preedit.area.as_ref().map(|area| &area.written);
        if preedit.tree.ptr_eq(&tree.identity()) {
            match written {
                Some(written) => close_area(tree, preedit.node, written),
                None => tree.end_text_composition(preedit.node),
            }
        } else if preedit.tree.strong_count() > 0 {
            // Another tree is in place. End it when its own comes back.
            self.orphaned_compositions
                .push((preedit.tree.clone(), preedit.node, written.cloned()));
        }
    }

    pub(super) fn end_orphaned_compositions(&mut self) {
        let Some(core) = &self.core else { return };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let current = tree.identity();
        self.orphaned_compositions.retain(|(owner, node, area)| {
            if owner.ptr_eq(&current) {
                match area {
                    Some(written) => close_area(tree, *node, written),
                    None => tree.end_text_composition(*node),
                }
                return false;
            }
            owner.strong_count() > 0
        });
    }

    /// Before a key press: end a composition whose marked text was just
    /// cleared. On Linux the key can come in the same turn, X11 having ended
    /// the composition, and it is the editor's. macOS can forward the very key
    /// that cleared the text, so there it stays held until the turn ends.
    pub(super) fn end_cleared_preedit(&mut self, platform: &str) {
        if platform == "linux" && self.preedit.as_ref().is_some_and(|p| !p.visible) {
            self.drop_preedit();
            self.redraw_requested = true;
        }
    }

    /// The one way to drop the marked text: its composition ends with it.
    pub(super) fn drop_preedit(&mut self) -> bool {
        let Some(preedit) = self.preedit.take() else {
            return false;
        };
        self.end_composition(&preedit);
        self.fire_action_reports();
        true
    }
}

#[cfg(all(test, winit_shell))]
mod tests;
