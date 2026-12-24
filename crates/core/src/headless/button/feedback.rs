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

/// What to copy: the view's input.
#[derive(PartialEq)]
struct ClipboardText(String);

/// The requests made so far: the button's own state.
#[derive(Clone, PartialEq)]
struct ClipboardButton {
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
    tree.set_binding(id, ClipboardText(text));
    tree.set_binding(
        id,
        ClipboardButton {
            latest: 0,
            copied: None,
        },
    );
    tree.declare_own::<ClipboardButton>(id);
}

pub(crate) fn clipboard_text(tree: &AppTree, id: NodeId) -> Option<&str> {
    tree.binding::<ClipboardText>(id)
        .map(|text| text.0.as_str())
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
    let text = clipboard_text(tree, id)?.to_owned();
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
