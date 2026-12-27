//! Marked text that this host keeps outside the field's value. The tree holds
//! an open composition for it, so that a program's write waits (ADR 0026).

use std::sync::Weak;

use mikui_runtime::{AppTree, NodeId, NodeKind};

use super::WgpuApp;
use crate::text_edit::TextEditState;

/// Value, caret and anchor of a field.
type FieldState = (String, usize, Option<usize>);

pub(super) struct TextFieldPreedit {
    pub(super) node: NodeId,
    /// The tree that holds the composition.
    pub(super) tree: Weak<()>,
    /// Whether that tree opened one: a read-only field takes none.
    pub(super) composing: bool,
    /// The field under the marked text. Only a user's edit moves it.
    pub(super) base: Option<FieldState>,
    pub(super) state: TextEditState,
    pub(super) show_caret: bool,
    pub(super) visible: bool,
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
            && field_state(tree, node) == preedit.base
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
        tree.set_text_composition_preedit(node, shown_edit(&state));
        self.preedit = Some(TextFieldPreedit {
            node,
            tree: owner,
            composing,
            base,
            state,
            show_caret,
            visible: true,
        });
    }

    /// Keep the composition open while nothing is marked: a commit may follow.
    pub(super) fn hide_preedit(&mut self) -> bool {
        let (Some(preedit), Some(core)) = (&mut self.preedit, &self.core) else {
            return false;
        };
        core.borrow_mut()
            .tree_mut()
            .set_text_composition_preedit(preedit.node, None);
        std::mem::replace(&mut preedit.visible, false)
    }

    /// Close the composition of a marked text that was taken off the host. No
    /// report is fired here.
    pub(super) fn end_composition(&mut self, preedit: &TextFieldPreedit) {
        let Some(core) = &self.core else { return };
        if !preedit.composing {
            return;
        }
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        if preedit.tree.ptr_eq(&tree.identity()) {
            tree.end_text_composition(preedit.node);
        } else if preedit.tree.strong_count() > 0 {
            // Another tree is in place. End it when its own comes back.
            self.orphaned_compositions
                .push((preedit.tree.clone(), preedit.node));
        }
    }

    pub(super) fn end_orphaned_compositions(&mut self) {
        let Some(core) = &self.core else { return };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let current = tree.identity();
        self.orphaned_compositions.retain(|(owner, node)| {
            if owner.ptr_eq(&current) {
                tree.end_text_composition(*node);
                return false;
            }
            owner.strong_count() > 0
        });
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
