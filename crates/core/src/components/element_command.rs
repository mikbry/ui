//! Element commands and the platform effects they can request.

use mikui_runtime::{AppTree, NodeId};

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

pub struct CommandResult {
    pub changed: Option<NodeId>,
    pub effect: Effect,
}

pub enum Effect {
    None,
    Copy(String),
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
