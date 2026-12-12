use mikui_runtime::{AppTree, ClassParseError, NodeId, StyleClass, TextVariant};

use super::{Component, LowerToTree, LoweringRegistry};

/// Cross-platform `Label` — a caption for a form control (#581).
///
/// Per the issue's own methodology note, this is a thin reuse of the
/// existing `NodeKind::Text` primitive rather than a new `NodeKind::Custom`
/// schema: it always lowers with [`TextVariant::Label`], which every
/// backend already resolves to a distinct look —
/// `mikui-wgpu`'s `text_font_size_px`/`text_variant_theme_style` map it to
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
/// Web is the only backend this reaches: [`super::Checkbox`]'s own
/// `"checkbox"` custom node already renders a real `<input
/// type="checkbox">` (`crates/web/src/render.rs::render_checkbox`), so
/// `for`/`id` is the browser's own native association — no ARIA needed.
/// Native/canvas have no accessible-name story of their own to wire at
/// all yet (see `render.rs::apply_aria_attributes`'s own doc: "the
/// `mikui-wgpu`/native `AccessKit` half stays separately tracked, blocked
/// on #56").
pub struct Label {
    content: String,
    class: String,
    for_id: Option<String>,
}

impl Label {
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            class: String::new(),
            for_id: None,
        }
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Binds this label to the control carrying the same token via
    /// [`super::Checkbox::id`] — see this struct's own doc for the full
    /// rationale.
    pub fn for_id(mut self, for_id: impl Into<String>) -> Self {
        self.for_id = Some(for_id.into());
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
        let content = std::mem::take(&mut self.content);
        let class = std::mem::take(&mut self.class);
        let for_id = self.for_id.take();
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(
            tree.push_text_with_for_id_unchecked(
                parent,
                content,
                TextVariant::Label,
                style,
                for_id,
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;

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
}
