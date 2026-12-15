use mikui_runtime::{AppTree, ClassParseError, NodeId, StyleClass};

use super::{Component, LowerToTree, LoweringRegistry};

/// Cross-platform `Card` container — a [`super::View`]-shaped flex container
/// with themed card chrome (fill, border, rounded corners) every backend
/// paints through its own native surface primitive. See ADR 0015 for the
/// promotion process this is the first proof of beyond `Button`.
pub struct Card {
    class: String,
    retired: mikui_runtime::tree::Retired,
    children: Vec<Box<dyn Component>>,
}

impl Card {
    pub fn new() -> Self {
        Self {
            class: String::new(),
            retired: Default::default(),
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

    pub fn children_len(&self) -> usize {
        self.children.len()
    }
}

impl Default for Card {
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Card {}

impl LowerToTree for Card {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let class = std::mem::take(&mut self.class);
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let id = tree.push_card_unchecked(parent, style);
        registry.lower_children(&mut self.children, &mut self.retired.scope(tree), id)?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Button, Mikui, Text};
    use mikui_runtime::NodeKind;

    #[test]
    fn card_lowers_to_a_card_node_with_its_children() {
        let app = Mikui::new().child(
            Card::new()
                .class("p-6")
                .child(Text::new("a"))
                .child(Button::new("ok")),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let card = app.tree().get(root.children[0]).unwrap();
        assert!(matches!(card.kind, NodeKind::Card(_)));
        assert_eq!(card.class.raw(), "p-6");
        assert_eq!(card.children.len(), 2);
    }
}
