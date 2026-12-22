//! The status announcement belongs to the whole message. An interactive
//! message uses its link or button semantics instead of a second live region.
use mikui_runtime::{AccessRole, AccessSemantics};
use std::rc::Rc;

pub(crate) enum Interaction {
    Link(String),
    Button(Rc<dyn Fn()>),
}

#[derive(Default)]
pub(crate) struct Message {
    pub interaction: Option<Interaction>,
    pub status: bool,
    pub name: Option<String>,
}

impl Message {
    pub fn label(&self) -> Option<&str> {
        self.name.as_deref().filter(|name| !name.trim().is_empty())
    }

    pub fn semantics(&self, content: &str) -> Option<AccessSemantics> {
        if self.interaction.is_some() || (!self.status && self.label().is_none()) {
            return None;
        }
        let name = self.label().unwrap_or(content);
        Some(AccessSemantics {
            role: if self.status {
                AccessRole::Status
            } else if content.is_empty() {
                AccessRole::Image
            } else {
                AccessRole::Group
            },
            name: (!name.is_empty()).then(|| name.to_owned()),
            ..Default::default()
        })
    }
}
