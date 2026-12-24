use mikui_runtime::rich_text::RichText;
use mikui_runtime::{AppTree, ClassParseError, NodeId, StyleClass, TextVariant};

use super::{Component, LowerToTree, LoweringRegistry};

/// Cross-platform `Text` component.
pub struct Text {
    content: TextContent,
    class: String,
    variant: TextVariant,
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
        Ok(match content {
            TextContent::Plain(text) => tree.push_text_unchecked(parent, text, variant, style),
            TextContent::Rich(text) => tree.push_rich_text_unchecked(parent, text, variant, style),
        })
    }
}
