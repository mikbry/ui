use mikui_runtime::{AppTree, AspectRatioValue, ClassParseError, NodeId, NodeKind};

use super::{Component, Image, LowerToTree, LoweringRegistry, View};

/// Width-driven frame following shadcn/ui's Radix Aspect Ratio. Defaults to
/// square. As in the reference, classes style the inner content; constrain
/// width with an enclosing View. Descendants do not contribute to the reserved
/// height and may overflow. Image fitting belongs to the child.
///
/// ```
/// use mikui_core::prelude::*;
/// let app = Mikui::new().child(
///     View::new().class("max-w-80").child(
///         AspectRatio::new().ratio(16, 9).class("bg-card")
///             .child(Text::new("16:9")),
///     ),
/// );
/// ```
pub struct AspectRatio {
    ratio: AspectRatioValue,
    view: View,
    image: Option<Image>,
    origin: crate::origin::Origin,
}

impl AspectRatio {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            ratio: AspectRatioValue::new(1, 1).unwrap(),
            view: View::new(),
            image: None,
        }
    }

    /// Set positive width:height parts (e.g. 16, 9).
    ///
    /// # Panics
    /// Panics if either part is zero.
    pub fn ratio(mut self, width: u32, height: u32) -> Self {
        self.ratio = AspectRatioValue::new(width, height)
            .expect("AspectRatio requires positive width and height");
        self
    }

    /// Fill the entire ratio frame with an image, behind any child content.
    /// The image's fit decides whether the source is cropped or letterboxed.
    pub fn image(mut self, image: Image) -> Self {
        self.image = Some(image);
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.view = self.view.class(class);
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.view = self.view.child(child);
        self
    }
}

impl Default for AspectRatio {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for AspectRatio {}

impl LowerToTree for AspectRatio {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        // Keep the reference's ratio wrapper + content structure, using the
        // existing View path so layout, painting, semantics and events compose.
        let id = tree.push_view(parent, "")?;
        let NodeKind::View(props) = &mut tree.get_mut(id).unwrap().kind else {
            unreachable!("View lowering produces a View")
        };
        props.aspect_ratio = Some(self.ratio);
        if let Some(mut image) = self.image.take() {
            image.lower_to_tree(tree, id, registry)?;
        }
        self.view.lower_to_tree(tree, id, registry)?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Button, Mikui};

    #[test]
    fn shared_frame_contains_an_ordinary_content_view_and_control() {
        let app = Mikui::new().child(
            AspectRatio::new()
                .ratio(16, 9)
                .class("bg-card")
                .child(Button::new("Play").on_press(|| {})),
        );
        let tree = app.tree();
        let frame = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        let NodeKind::View(props) = &frame.kind else {
            panic!("ratio View")
        };
        assert_eq!(props.aspect_ratio, AspectRatioValue::new(16, 9));
        assert!(frame.class.raw().is_empty());
        let content = tree.get(frame.children[0]).unwrap();
        assert_eq!(content.class.raw(), "bg-card");
        let NodeKind::Button(button) = &tree.get(content.children[0]).unwrap().kind else {
            panic!("button")
        };
        assert!(button.on_press.is_some());
    }

    #[test]
    fn square_default_and_old_view_serialization_are_stable() {
        let app = Mikui::new().child(AspectRatio::default());
        let frame = app
            .tree()
            .get(app.tree().get(app.tree().root()).unwrap().children[0])
            .unwrap();
        let NodeKind::View(props) = &frame.kind else {
            panic!("ratio View")
        };
        assert_eq!(props.aspect_ratio.unwrap().height_for_width(80.0), 80.0);
        let old: mikui_runtime::ViewProps = serde_json::from_str("{}").unwrap();
        assert_eq!(serde_json::to_string(&old).unwrap(), "{}");
        let roundtrip = serde_json::from_str::<mikui_runtime::ViewProps>(
            &serde_json::to_string(props).unwrap(),
        )
        .unwrap();
        assert_eq!(&roundtrip, props);
        assert!(serde_json::from_str::<AspectRatioValue>(r#"{"width":0,"height":9}"#).is_err());
        assert!(AspectRatioValue::new(16, 0).is_none());
    }

    #[test]
    #[should_panic(expected = "positive width and height")]
    fn zero_ratio_is_rejected_at_construction() {
        let _ = AspectRatio::new().ratio(0, 9);
    }
}
