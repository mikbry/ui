use mikui_runtime::{
    tree_access_semantics, view_geometry::ElementAttributes, AccessRole, AppTree, ClassParseError,
    Node, NodeId, NodeKind, StyleClass, TextVariant,
};

use super::{view_input::Passive, Component, LowerToTree, LoweringRegistry};

/// Cross-platform `Label` — a caption for a form control (#581).
///
/// Per the issue's own methodology note, this is a thin reuse of the
/// existing `NodeKind::Text` primitive rather than a new `NodeKind::Custom`
/// schema: it always lowers with [`TextVariant::Label`], which every
/// backend already resolves to a distinct look —
/// `mikui-graphics`'s `text_font_size_px`/`text_variant_theme_style` map it to
/// a 14px muted style, `mikui-console` renders it as `Line::Muted` (see
/// `mikui_console::components::walk_children`'s `NodeKind::Text` arm) —
/// so both backends already supported this variant correctly before this
/// component existed; only [`super::Text::variant`] had no builder that
/// ever set it.
///
/// `mikui-web` is the one backend that needed new code: before #581, every
/// `NodeKind::Text` node — regardless of variant — rendered as a plain
/// `<p>` (`render_node`'s own doc now explains why `TextVariant::Label`
/// is the one exception, rendering a real `<label>` element instead).
///
/// `for_id` (#581 review round 9: "A sibling `Label::new("Email alerts")`
/// renders as a `<label>` with no `for` target, while the checkbox has
/// no accessible name… Add a public way to bind the label to its
/// control.") binds this label to a control via a plain string token the
/// caller picks — the same model HTML's own `<label for>`/`<input id>`
/// pair already uses, paired here with [`super::Checkbox::id`]. A token
/// rather than a `NodeId` deliberately: `Label`/`Checkbox` are ordinary
/// sibling children built declaratively in the same `.child(...)` chain,
/// before either one has been lowered to the tree, so no `NodeId` for the
/// checkbox exists yet at the point a caller would set it on the label.
///
/// The browser associates the label with the native input. The retained
/// accessibility tree uses the same token to name checkboxes and text
/// fields on the owned AppKit surface.
pub struct Label {
    content: String,
    class: String,
    for_id: Option<String>,
    standalone: bool,
    disabled: bool,
    origin: crate::origin::Origin,
}

impl Label {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            content: content.into(),
            class: String::new(),
            for_id: None,
            standalone: false,
            disabled: false,
        }
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Binds this label to the control carrying the same token via
    /// [`super::Checkbox::id`] or [`super::TextField::id`].
    pub fn for_id(mut self, for_id: impl Into<String>) -> Self {
        self.for_id = Some(for_id.into());
        self
    }

    /// Use the standalone label recipe beside a separate control.
    pub fn standalone(mut self) -> Self {
        self.standalone = true;
        self
    }

    /// Dim the text, for a label beside a disabled control.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Component for Label {}

impl LowerToTree for Label {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let content = std::mem::take(&mut self.content);
        let authored = std::mem::take(&mut self.class);
        let class = if self.standalone {
            let recipe = mikui_style::label::label().class;
            format!("{recipe} {authored}").trim_end().to_owned()
        } else {
            authored
        };
        let for_id = self.for_id.take();
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let id = tree.push_text_with_for_id_unchecked(
            parent,
            content,
            TextVariant::Label,
            style,
            for_id,
        );
        if self.standalone {
            tree.set_presentation(id, Passive);
            tree.set_presentation(id, ElementAttributes(vec![("data-slot", "label".into())]));
        }
        if self.disabled {
            tree.declare_opacity(id, mikui_style::field::field().disabled_opacity);
            tree.set_presentation(id, mikui_runtime::view_geometry::GroupOpacity);
        }
        Ok(id)
    }
}

/// Resolve the label's named control in tree order, including disabled controls.
/// Like a native label, the first matching ID determines the association.
pub fn associated_control(tree: &AppTree, label: NodeId) -> Option<NodeId> {
    let NodeKind::Text(text) = &tree.get(label)?.kind else {
        return None;
    };
    if text.variant != TextVariant::Label {
        return None;
    }
    let token = text.for_id.as_deref().filter(|token| !token.is_empty())?;
    let mut pending = vec![tree.root()];
    while let Some(id) = pending.pop() {
        let Some(node) = tree.get(id) else { continue };
        if element_id(tree, node) == Some(token) {
            return matches!(
                tree_access_semantics(tree, node).role,
                AccessRole::Button
                    | AccessRole::Checkbox(_)
                    | AccessRole::ComboBox
                    | AccessRole::Radio(_)
                    | AccessRole::Slider
                    | AccessRole::Textarea
                    | AccessRole::TextField
                    | AccessRole::ToggleButton(_)
            )
            .then_some(id);
        }
        pending.extend(node.children.iter().rev().copied());
    }
    None
}

fn element_id<'a>(tree: &'a AppTree, node: &'a Node) -> Option<&'a str> {
    let explicit = tree
        .presentation::<ElementAttributes>(node.id)
        .and_then(|attributes| {
            attributes
                .0
                .iter()
                .rev()
                .find_map(|(name, value)| (*name == "id").then_some(value.as_str()))
        });
    explicit.or_else(|| match &node.kind {
        NodeKind::TextField(field) => field.id.as_deref(),
        NodeKind::Custom { props, .. } => props["id"].as_str(),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Checkbox, Mikui, TextField, View};

    #[test]
    fn label_lowers_to_a_text_node_with_the_label_variant() {
        let app = Mikui::new().child(Label::new("Email"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Text(text) = &node.kind else {
            panic!("expected a Text node")
        };
        assert_eq!(text.content, "Email");
        assert_eq!(text.variant, TextVariant::Label);
        assert_eq!(text.for_id, None, "no for_id was set");
        assert!(node.class.raw().is_empty());
    }

    #[test]
    fn standalone_label_lowers_recipe_and_keeps_native_semantics() {
        let app = Mikui::new().child(Label::new("Terms").for_id("terms").standalone());
        let tree = app.tree();
        let node = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        assert!(node.resolved.font_medium);
        assert!(node.resolved.leading_none);
        assert!(tree.presentation::<Passive>(node.id).is_some());
        assert!(matches!(&node.kind, NodeKind::Text(text)
            if text.variant == TextVariant::Label && text.for_id.as_deref() == Some("terms")));
    }

    /// #581 review round 9: `for_id` must reach the lowered `TextProps`
    /// unchanged, the one new piece of data this round's fix adds.
    #[test]
    fn label_for_id_reaches_the_lowered_text_node() {
        let app = Mikui::new().child(Label::new("Email alerts").for_id("email-alerts"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Text(text) = &node.kind else {
            panic!("expected a Text node")
        };
        assert_eq!(text.for_id, Some("email-alerts".to_string()));
    }

    #[test]
    fn a_disabled_label_is_dimmed() {
        for (disabled, opacity) in [(false, 1.0), (true, 0.5)] {
            let app = Mikui::new().child(Label::new("Terms").disabled(disabled));
            let root = app.tree().get(app.tree().root()).unwrap();
            let node = app.tree().get(root.children[0]).unwrap();
            assert_eq!(node.transform.opacity, opacity);
        }
    }

    #[test]
    fn associated_control_uses_document_order_and_keeps_disabled_first_matches() {
        let mut app = Mikui::new()
            .child(View::new().child(Checkbox::new().id("contact").disabled(true)))
            .child(Label::new("Contact").for_id("contact"))
            .child(TextField::new("").id("contact"));
        let tree = app.tree_mut();
        let root = tree.root();
        let children = tree.get(root).unwrap().children.clone();
        let disabled = tree.get(children[0]).unwrap().children[0];
        let label = children[1];
        let editor = children[2];
        assert_eq!(associated_control(tree, label), Some(disabled));
        tree.reorder_children(root, &[editor, children[0], label]);
        assert_eq!(associated_control(tree, label), Some(editor));
        tree.remove_node(editor);
        assert_eq!(associated_control(tree, label), Some(disabled));
        tree.remove_node(disabled);
        assert_eq!(associated_control(tree, label), None);
    }

    #[test]
    fn an_unlabelable_first_id_does_not_redirect_to_a_later_control() {
        let mut app = Mikui::new()
            .child(View::new())
            .child(Checkbox::new().id("terms"))
            .child(Label::new("Terms").for_id("terms"));
        let tree = app.tree_mut();
        let children = tree.get(tree.root()).unwrap().children.clone();
        tree.set_presentation(children[0], ElementAttributes(vec![("id", "terms".into())]));
        assert_eq!(associated_control(tree, children[2]), None);
    }
}
