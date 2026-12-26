use mikui_runtime::{AppTree, ClassParseError, NodeId, StyleClass};

use super::{Component, LowerToTree, LoweringRegistry};
use crate::layout::Direction;

/// Native document structure for a composed view.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Structure {
    Navigation,
    OrderedList,
    ListItem,
    Span,
}

/// Cross-platform `View` container.
pub struct View {
    direction: Option<Direction>,
    selectable: Option<bool>,
    structure: Option<(Structure, mikui_runtime::view_geometry::ElementAttributes)>,
    class: String,
    retired: mikui_runtime::tree::Retired,
    children: Vec<Box<dyn Component>>,
    origin: crate::origin::Origin,
}

impl View {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            direction: None,
            selectable: None,
            structure: None,
            class: String::new(),
            retired: Default::default(),
            children: Vec::new(),
        }
    }

    /// Scope inline flow to this View. A nested View can override it.
    /// Source, keyboard and action order are unchanged.
    pub fn direction(mut self, direction: Direction) -> Self {
        self.direction = Some(direction);
        self
    }

    /// Set whether the text inside this View can be selected and copied. A
    /// nested View or Text can override it.
    ///
    /// In a native window text is not selectable unless this is set, because a
    /// drag over text belongs to rows, sliders and scrolling. Set it on a
    /// `View` for everything inside. In a page made by the DOM renderer the
    /// browser selects text and this setting changes nothing there. In the
    /// terminal the selection is the terminal's own; while an application
    /// captures the mouse, as with an open menu, most terminals need a modifier
    /// key held to drag one.
    ///
    /// Preformatted text, as in a code block, cannot be selected yet, whatever
    /// this setting says.
    ///
    /// The first click of a double click is a click: a row with an action acts
    /// on it, and the second click, which takes the word, does not act again.
    pub fn selectable(mut self, selectable: bool) -> Self {
        self.selectable = Some(selectable);
        self
    }

    pub(crate) fn structure(
        mut self,
        kind: Structure,
        attributes: &'static [(&'static str, &'static str)],
    ) -> Self {
        self.structure = Some((
            kind,
            mikui_runtime::view_geometry::ElementAttributes(
                attributes
                    .iter()
                    .map(|&(key, value)| (key, value.into()))
                    .collect(),
            ),
        ));
        self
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
    #[cfg_attr(debug_assertions, track_caller)]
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
        let _origin = self.origin.enter();
        let class = std::mem::take(&mut self.class);
        let style = StyleClass::from_str(class);
        // Validate eagerly so showcase typos surface at construction.
        let _ = style.parse()?;
        let id = tree.push_view_unchecked(parent, style);
        if let Some((kind, attributes)) = self.structure.take() {
            tree.set_presentation(id, kind);
            tree.set_presentation(id, attributes);
        }
        if let Some(direction) = self.direction {
            tree.set_direction(id, Some(direction));
        }
        if let Some(selectable) = self.selectable {
            tree.set_selectable(id, Some(selectable));
        }
        registry.lower_children(&mut self.children, &mut self.retired.scope(tree), id)?;
        Ok(id)
    }
}

/// A retained view can update existing elements in response to local input.
/// The renderer forwards changes and projects these element IDs. The update
/// function and any state transitions remain in core.
#[derive(Clone, Debug)]
pub struct ViewUpdate {
    apply: fn(&mut AppTree, NodeId) -> Option<()>,
    outputs: Vec<NodeId>,
}

impl PartialEq for ViewUpdate {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::fn_addr_eq(self.apply, other.apply) && self.outputs == other.outputs
    }
}

impl ViewUpdate {
    pub(crate) fn new(apply: fn(&mut AppTree, NodeId) -> Option<()>, outputs: Vec<NodeId>) -> Self {
        Self { apply, outputs }
    }
    pub fn outputs(&self) -> &[NodeId] {
        &self.outputs
    }
    pub fn refresh(tree: &mut AppTree, id: NodeId) -> Option<()> {
        let apply = tree.binding::<Self>(id)?.apply;
        apply(tree, id)
    }
}

/// Toggle visibility without replacing classes supplied after mounting.
pub(crate) fn set_visible(tree: &mut AppTree, id: NodeId, visible: bool) {
    let Some(node) = tree.get(id) else { return };
    if node.resolved.hidden != visible {
        return;
    }
    let mut class = node
        .class
        .raw()
        .split_whitespace()
        .filter(|token| *token != "hidden")
        .collect::<Vec<_>>();
    if !visible {
        class.push("hidden");
    }
    let class = class.join(" ");
    let _ = tree.set_class(id, &class);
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
