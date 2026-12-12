use mikui_runtime::{AppTree, ClassParseError, NodeId};

use super::{Component, Image, LowerToTree, LoweringRegistry, Text, View};

/// Cross-platform `Avatar` (#582) — an image with a fallback (initials),
/// shadcn's `avatar.tsx` shape.
///
/// Unlike [`super::Badge`]/[`super::Alert`], this is pure composition over
/// [`View`]/[`Text`]/[`Image`] — no `NodeKind::Custom` type, no
/// `mikui-core::headless` module, and no backend wiring needed at all: an
/// `Avatar` is just a themed wrapper around primitives every backend
/// already renders, the same way [`super::Card`]'s own chrome composes
/// existing primitives rather than inventing a leaf type. There is no
/// "image failed to load" runtime state to track: [`Image::from_encoded`]
/// decodes synchronously at construction time, so the caller already
/// knows whether it has a usable image before building the `Avatar` at
/// all — passing `None`/skipping [`Avatar::image`] *is* the fallback path.
pub struct Avatar {
    fallback: String,
    image: Option<Image>,
    class: String,
}

impl Avatar {
    pub fn new(fallback: impl Into<String>) -> Self {
        Self {
            fallback: fallback.into(),
            image: None,
            class: String::new(),
        }
    }

    /// Render this image instead of the fallback initials.
    pub fn image(mut self, image: Image) -> Self {
        self.image = Some(image);
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Component for Avatar {}

impl LowerToTree for Avatar {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let class = std::mem::take(&mut self.class);
        let mut wrapper = View::new().class(format!("avatar {class}"));
        wrapper = match self.image.take() {
            Some(image) => wrapper.child(image),
            None => wrapper.child(Text::new(self.fallback.clone()).class("avatar-fallback")),
        };
        wrapper.lower_to_tree(tree, parent, registry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn avatar_without_an_image_renders_the_fallback_initials() {
        let app = Mikui::new().child(Avatar::new("JD"));

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        assert!(matches!(wrapper.kind, NodeKind::View(_)));
        assert!(wrapper.class.raw().contains("avatar"));
        assert_eq!(wrapper.children.len(), 1);

        let fallback = app.tree().get(wrapper.children[0]).unwrap();
        let NodeKind::Text(text) = &fallback.kind else {
            panic!("expected a Text fallback node")
        };
        assert_eq!(text.content, "JD");
    }

    #[test]
    fn avatar_with_an_image_renders_it_instead_of_the_fallback() {
        // A 1x1 transparent PNG.
        const PNG_1X1: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let image = Image::from_encoded(PNG_1X1).expect("valid PNG");
        let app = Mikui::new().child(Avatar::new("JD").image(image));

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        assert_eq!(wrapper.children.len(), 1);
        let child = app.tree().get(wrapper.children[0]).unwrap();
        assert!(matches!(child.kind, NodeKind::Image(_)));
    }

    #[test]
    fn avatar_carries_its_class_alongside_the_avatar_token() {
        let app = Mikui::new().child(Avatar::new("JD").class("h-10 w-10"));

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        assert_eq!(wrapper.class.raw(), "avatar h-10 w-10");
    }
}
