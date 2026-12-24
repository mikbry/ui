//! Headless clipboard acknowledgements and latched button activation.
//! Platform effects can arrive out of order or after unmount.
use mikui_runtime::{AppTree, NodeId, NodeKind};

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Pressed(pub bool);

pub(crate) fn toggle(tree: &mut AppTree, id: NodeId) -> Option<bool> {
    if !enabled(tree, id) {
        return None;
    }
    let pressed = !tree.binding::<Pressed>(id)?.0;
    tree.set_binding(id, Pressed(pressed));
    Some(pressed)
}

#[derive(Clone, PartialEq)]
struct ClipboardButton {
    text: String,
    latest: u64,
    copied: Option<u64>,
}

#[derive(Clone, Copy)]
pub struct CopyRequest {
    pub button: NodeId,
    sequence: u64,
}

pub const COPY_FEEDBACK_MS: i32 = 2000;

pub(crate) fn bind_clipboard(tree: &mut AppTree, id: NodeId, text: String) {
    tree.set_binding(
        id,
        ClipboardButton {
            text,
            latest: 0,
            copied: None,
        },
    );
}

pub(crate) fn clipboard_text(tree: &AppTree, id: NodeId) -> Option<&str> {
    tree.binding::<ClipboardButton>(id)
        .map(|button| button.text.as_str())
}

fn enabled(tree: &AppTree, id: NodeId) -> bool {
    !tree.inherits_disabled(id)
        && matches!(tree.get(id).map(|node| &node.kind), Some(NodeKind::Button(props)) if !props.disabled)
}

pub(crate) fn request_copy(tree: &mut AppTree, id: NodeId) -> Option<(String, CopyRequest)> {
    if !enabled(tree, id) {
        return None;
    }
    let mut button = tree.binding::<ClipboardButton>(id)?.clone();
    button.latest = button.latest.wrapping_add(1);
    let request = CopyRequest {
        button: id,
        sequence: button.latest,
    };
    let text = button.text.clone();
    tree.set_binding(id, button);
    Some((text, request))
}

/// Commit a platform-confirmed copy only while its button and request are current.
pub fn confirm_copy(tree: &mut AppTree, request: CopyRequest) -> bool {
    let id = request.button;
    let Some(mut button) = tree.binding::<ClipboardButton>(id).cloned() else {
        return false;
    };
    if button.latest != request.sequence || !enabled(tree, id) {
        return false;
    }
    button.copied = Some(request.sequence);
    tree.set_binding(id, button);
    true
}

/// Remove a prior success indicator without clearing feedback for a newer copy.
pub fn expire_copy(tree: &mut AppTree, request: CopyRequest) -> bool {
    let id = request.button;
    let Some(mut button) = tree.binding::<ClipboardButton>(id).cloned() else {
        return false;
    };
    if button.copied != Some(request.sequence) {
        return false;
    }
    button.copied = None;
    tree.set_binding(id, button);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::trial::Trial;
    use crate::components::Button;

    /// The other half of the copy button's problem in the comparison trial:
    /// declared as own state, so that a pending request survives, the same
    /// attachment never takes the new text.
    #[test]
    fn way_a_cannot_give_a_copy_button_new_text_as_own_state() {
        let trial = Trial::default();
        let build = |text| {
            let mut spare = trial.build(Button::new("Copy").copy_text(text));
            let root = spare.0.root();
            let id = spare.0.get(root).unwrap().children[0];
            spare.0.declare_own::<ClipboardButton>(id);
            spare
        };
        trial.apply(build("old")).unwrap();
        trial.apply(build("new")).unwrap();
        let tree = trial.live.borrow();
        let id = tree.get(tree.root()).unwrap().children[0];
        assert_eq!(clipboard_text(&tree, id), Some("old"), "wrong: new text");
    }
}
