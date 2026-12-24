//! Element commands and the platform effects they can request.

use mikui_runtime::reconcile::{Ids, RemapIds};
use mikui_runtime::{AppTree, ButtonIconPosition, IconDocument, NodeId, NodeKind};

#[derive(Clone, Copy)]
pub struct ElementCommand {
    pub owner: NodeId,
    pub invoke: fn(&mut AppTree, NodeId, NodeId) -> Option<CommandResult>,
}

impl PartialEq for ElementCommand {
    fn eq(&self, other: &Self) -> bool {
        self.owner == other.owner && std::ptr::fn_addr_eq(self.invoke, other.invoke)
    }
}

impl RemapIds for ElementCommand {
    fn remap_ids(&self, ids: &Ids) -> Self {
        Self {
            owner: ids.node(self.owner),
            invoke: self.invoke,
        }
    }
}

pub struct CommandResult {
    pub changed: Option<NodeId>,
    pub effect: Effect,
}

pub enum Effect {
    None,
    Copy(String),
    CopyWithFeedback { text: String, request: CopyRequest },
    Download { name: String, text: String },
    Animate(Animation),
}

#[derive(Clone, Copy)]
pub struct Animation {
    pub owner: NodeId,
    pub target: NodeId,
    pub step: fn(&mut AppTree, NodeId) -> bool,
}

pub fn dispatch(tree: &mut AppTree, button: NodeId) -> Option<CommandResult> {
    let command = *tree.binding::<ElementCommand>(button)?;
    (command.invoke)(tree, command.owner, button)
}

/// Element semantics supplied by the lowering component. The platform decides
/// how to express the role and state on its ordinary control.
#[derive(Clone, Copy, PartialEq)]
pub struct ButtonState {
    pub controls: NodeId,
    pub expanded: Option<bool>,
    pub pressed: Option<bool>,
}

impl RemapIds for ButtonState {
    fn remap_ids(&self, ids: &Ids) -> Self {
        Self {
            controls: ids.node(self.controls),
            ..*self
        }
    }
}

pub(crate) enum ButtonCommand {
    Copy(String),
    Toggle(bool),
}

#[derive(Clone, PartialEq)]
struct FeedbackIcon {
    position: ButtonIconPosition,
    idle: IconDocument,
    active: IconDocument,
}

use crate::headless::button::feedback;
pub use crate::headless::button::feedback::{CopyRequest, COPY_FEEDBACK_MS};

#[derive(Clone, Copy, PartialEq)]
pub struct CopyState {
    pub copied: bool,
}

pub(crate) fn bind_button(
    tree: &mut AppTree,
    id: NodeId,
    command: ButtonCommand,
    replacement: Option<(ButtonIconPosition, IconDocument)>,
    decided: bool,
) {
    if let Some((position, active)) = replacement {
        if let Some(NodeKind::Button(props)) = tree.get(id).map(|node| &node.kind) {
            if let Some(details) = &props.details {
                let idle = match position {
                    ButtonIconPosition::Start => &details.leading_icon,
                    ButtonIconPosition::End => &details.trailing_icon,
                };
                if let Some(idle) = idle.clone() {
                    tree.set_binding(
                        id,
                        FeedbackIcon {
                            position,
                            idle,
                            active,
                        },
                    );
                }
            }
        }
    }
    let icon = tree.binding::<FeedbackIcon>(id).cloned();
    let invoke: fn(&mut AppTree, NodeId, NodeId) -> Option<CommandResult> = match command {
        ButtonCommand::Copy(text) => {
            feedback::bind_clipboard(tree, id, text);
            tree.set_presentation(id, CopyState { copied: false });
            tree.declare_own::<CopyState>(id);
            keep_feedback(tree, id, icon, |live, id| {
                let copied = live.presentation::<CopyState>(id)?.copied;
                // Before a copy the view's idle icon is right.
                copied.then_some(true)
            });
            request_copy
        }
        ButtonCommand::Toggle(pressed) => {
            tree.set_binding(id, feedback::Pressed(pressed));
            project_pressed(tree, id, pressed);
            tree.declare_ids::<ButtonState>(id);
            if decided {
                keep_pressed
            } else {
                tree.declare_own::<feedback::Pressed>(id);
                tree.declare_own::<ButtonState>(id);
                keep_feedback(tree, id, icon, |live, id| {
                    live.binding::<feedback::Pressed>(id).map(|state| state.0)
                });
                toggle_pressed
            }
        }
    };
    tree.set_binding(id, ElementCommand { owner: id, invoke });
    tree.declare_ids::<ElementCommand>(id);
}

/// Transfer an ordinary Button command from fresh staging into its live tree.
/// Its owner and semantics use the new node ID, and copy feedback starts idle.
pub fn rebind_button_command(source: &AppTree, id: NodeId, target: &mut AppTree, new_id: NodeId) {
    let Some(command) = source
        .binding::<ElementCommand>(id)
        .filter(|command| command.owner == id)
    else {
        return;
    };
    let pressed = source.binding::<feedback::Pressed>(id).copied();
    let clipboard = feedback::clipboard_text(source, id);
    if pressed.is_none() && clipboard.is_none() {
        return;
    }
    if let Some(icon) = source.binding::<FeedbackIcon>(id).cloned() {
        target.set_binding(new_id, icon);
    }
    if let Some(pressed) = pressed {
        target.set_binding(new_id, pressed);
        project_pressed(target, new_id, pressed.0);
    }
    if let Some(text) = clipboard {
        feedback::bind_clipboard(target, new_id, text.to_owned());
        project_icon(target, new_id, false);
        target.set_presentation(new_id, CopyState { copied: false });
    }
    target.set_binding(
        new_id,
        ElementCommand {
            owner: new_id,
            invoke: command.invoke,
        },
    );
}

fn request_copy(tree: &mut AppTree, _owner: NodeId, id: NodeId) -> Option<CommandResult> {
    let (text, request) = feedback::request_copy(tree, id)?;
    Some(CommandResult {
        changed: None,
        effect: Effect::CopyWithFeedback { text, request },
    })
}

pub fn confirm_copy(tree: &mut AppTree, request: CopyRequest) -> bool {
    if !feedback::confirm_copy(tree, request) {
        return false;
    }
    let id = request.button;
    project_icon(tree, id, true);
    tree.set_presentation(id, CopyState { copied: true });
    true
}

pub fn expire_copy(tree: &mut AppTree, request: CopyRequest) -> bool {
    if !feedback::expire_copy(tree, request) {
        return false;
    }
    let id = request.button;
    project_icon(tree, id, false);
    tree.set_presentation(id, CopyState { copied: false });
    true
}

/// A decided button waits for the application to say whether it is pressed.
fn keep_pressed(tree: &mut AppTree, _: NodeId, _: NodeId) -> Option<CommandResult> {
    tree.request_run();
    None
}

fn toggle_pressed(tree: &mut AppTree, _owner: NodeId, id: NodeId) -> Option<CommandResult> {
    let pressed = feedback::toggle(tree, id)?;
    project_pressed(tree, id, pressed);
    Some(CommandResult {
        changed: Some(id),
        effect: Effect::None,
    })
}

fn project_pressed(tree: &mut AppTree, id: NodeId, pressed: bool) {
    project_icon(tree, id, pressed);
    tree.set_presentation(
        id,
        ButtonState {
            controls: id,
            expanded: None,
            pressed: Some(pressed),
        },
    );
}

/// The icon of a kept state is part of the node's input, so a later view's
/// node has to show the live state before it is compared. `active` returns
/// `None` to leave the icon as the view gave it.
fn keep_feedback(
    tree: &mut AppTree,
    id: NodeId,
    icon: Option<FeedbackIcon>,
    active: fn(&AppTree, NodeId) -> Option<bool>,
) {
    if let Some(icon) = icon {
        tree.set_before_compare(id, move |live, live_id, kind| {
            if let Some(active) = active(live, live_id) {
                show_icon(kind, &icon, active);
            }
        });
    }
}

fn project_icon(tree: &mut AppTree, id: NodeId, active: bool) {
    let Some(icon) = tree.binding::<FeedbackIcon>(id).cloned() else {
        return;
    };
    if let Some(node) = tree.get_mut(id) {
        show_icon(&mut node.kind, &icon, active);
    }
}

fn show_icon(kind: &mut NodeKind, icon: &FeedbackIcon, active: bool) {
    let NodeKind::Button(props) = kind else {
        return;
    };
    let Some(details) = &mut props.details else {
        return;
    };
    let slot = match icon.position {
        ButtonIconPosition::Start => &mut details.leading_icon,
        ButtonIconPosition::End => &mut details.trailing_icon,
    };
    let shown = if active { &icon.active } else { &icon.idle };
    *slot = Some(shown.clone());
}

pub fn feedback_icon_position(tree: &AppTree, id: NodeId) -> Option<ButtonIconPosition> {
    tree.binding::<FeedbackIcon>(id).map(|icon| icon.position)
}
