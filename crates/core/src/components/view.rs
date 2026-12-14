use mikui_runtime::{AppTree, ClassParseError, NodeId, StyleClass};

use super::{Component, LowerToTree, LoweringRegistry};

/// Cross-platform `View` container.
pub struct View {
    class: String,
    children: Vec<Box<dyn Component>>,
}

impl View {
    pub fn new() -> Self {
        Self {
            class: String::new(),
            children: Vec::new(),
        }
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }

    pub fn class_name(&self) -> &str {
        &self.class
    }

    /// Number of direct children. Replaces the legacy `&Vec<Box<dyn …>>`
    /// accessor — exposing the raw vec is no longer useful because the
    /// builder is consumed during lowering.
    pub fn children_len(&self) -> usize {
        self.children.len()
    }
}

impl Default for View {
    fn default() -> Self {
        Self::new()
    }
}

impl Component for View {}

impl LowerToTree for View {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let class = std::mem::take(&mut self.class);
        let style = StyleClass::from_str(class);
        // Validate eagerly so showcase typos surface at construction.
        let _ = style.parse()?;
        let id = tree.push_view_unchecked(parent, style);
        let mut children = std::mem::take(&mut self.children).into_iter();
        while let Some(mut child) = children.next() {
            if let Err(error) = registry.lower(&mut *child, tree, id) {
                // Let the enclosing builder retire the failed child and
                // unvisited siblings together with any staged handlers.
                self.children.push(child);
                self.children.extend(children);
                return Err(error);
            }
        }
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Mikui, Text};
    use mikui_runtime::NodeKind;

    #[test]
    fn lowering_preserves_class_and_children() {
        let app = Mikui::new().child(
            View::new()
                .class("flex items-center")
                .child(Text::new("a"))
                .child(Text::new("b")),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        assert_eq!(root.children.len(), 1);
        let view = app.tree().get(root.children[0]).unwrap();
        assert!(matches!(view.kind, NodeKind::View(_)));
        assert_eq!(view.class.raw(), "flex items-center");
        assert!(view.resolved.flex);
        assert!(view.resolved.items_center);
        assert_eq!(view.children.len(), 2);
    }
}
