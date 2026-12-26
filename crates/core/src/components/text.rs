use mikui_runtime::rich_text::RichText;
use mikui_runtime::{AppTree, ClassParseError, NodeId, StyleClass, TextVariant};

use super::{Component, LowerToTree, LoweringRegistry};

/// Cross-platform `Text` component.
///
/// In a native window text is not selectable unless
/// [`selectable`](Self::selectable) is set, because a drag over text belongs to
/// rows, sliders and scrolling. Set it on a [`View`](super::View) for
/// everything inside. In a page made by the DOM renderer the browser selects
/// text and this setting changes nothing there. In the terminal the selection
/// is the terminal's own; while an application captures the mouse, as with an
/// open menu, most terminals need a modifier key held to drag one.
///
/// Preformatted text, as in a code block, cannot be selected yet, whatever
/// this setting says.
pub struct Text {
    content: TextContent,
    class: String,
    variant: TextVariant,
    selectable: Option<bool>,
    origin: crate::origin::Origin,
}

enum TextContent {
    Plain(String),
    Rich(RichText),
}

impl Text {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            content: TextContent::Plain(content.into()),
            class: String::new(),
            variant: TextVariant::Body,
            selectable: None,
        }
    }

    /// Create text from host-sanitized markup using the inline subset
    /// described by [`RichText::from_markup`].
    ///
    /// The web DOM and WGPU renderers display inline styles. WGPU uses
    /// authored bold and italic faces when available through the host's
    /// text system. Backends without inline styling receive the plain text
    /// with its breaks.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn from_markup(markup: &str) -> Self {
        Self {
            content: TextContent::Rich(RichText::from_markup(markup)),
            ..Self::new(String::new())
        }
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn variant(mut self, variant: TextVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Set whether this text can be selected and copied, over the setting of
    /// the Views around it.
    ///
    /// In a native window text is not selectable unless this is set, because a
    /// drag over text belongs to rows, sliders and scrolling. Set it on a
    /// [`View`](super::View) for everything inside. In a page made by the DOM
    /// renderer the browser selects text and this setting changes nothing
    /// there. In the terminal the selection is the terminal's own; while an
    /// application captures the mouse, as with an open menu, most terminals
    /// need a modifier key held to drag one.
    ///
    /// Preformatted text, as in a code block, cannot be selected yet, whatever
    /// this setting says.
    pub fn selectable(mut self, selectable: bool) -> Self {
        self.selectable = Some(selectable);
        self
    }

    pub fn content(&self) -> &str {
        match &self.content {
            TextContent::Plain(text) => text,
            TextContent::Rich(text) => text.as_str(),
        }
    }

    pub fn class_name(&self) -> &str {
        &self.class
    }

    pub fn text_variant(&self) -> &TextVariant {
        &self.variant
    }
}

impl Component for Text {}

impl LowerToTree for Text {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let content = std::mem::replace(&mut self.content, TextContent::Plain(String::new()));
        let class = std::mem::take(&mut self.class);
        let variant = self.variant;
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let id = match content {
            TextContent::Plain(text) => tree.push_text_unchecked(parent, text, variant, style),
            TextContent::Rich(text) => tree.push_rich_text_unchecked(parent, text, variant, style),
        };
        if let Some(selectable) = self.selectable {
            tree.set_selectable(id, Some(selectable));
        }
        Ok(id)
    }
}
