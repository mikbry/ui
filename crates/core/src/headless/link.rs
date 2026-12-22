//! Native navigation semantics shared by container links.
use mikui_runtime::{AccessRole, AccessSemantics, AppTree, NodeId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub name: String,
    pub href: String,
    pub new_tab: bool,
}

impl Link {
    pub(crate) fn bind(self, tree: &mut AppTree, id: NodeId) {
        tree.set_presentation(
            id,
            AccessSemantics {
                role: AccessRole::Link,
                name: Some(self.name.clone()),
                focusable: true,
                ..Default::default()
            },
        );
        tree.set_binding(id, self);
    }
}
