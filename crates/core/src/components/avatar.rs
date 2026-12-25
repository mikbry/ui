use mikui_runtime::{AppTree, ClassParseError, NodeId};

use super::{Component, Icon, Image, LowerToTree, LoweringRegistry, Text, View};

/// The size of an Avatar using the component's circular presentation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum AvatarSize {
    Sm,
    #[default]
    Default,
    Lg,
    Xl,
}

impl AvatarSize {
    /// Side of the circular image box, in logical pixels.
    pub fn pixels(self) -> u32 {
        match self {
            Self::Sm => 24,
            Self::Default => 32,
            Self::Lg => 40,
            Self::Xl => 48,
        }
    }

    fn token(self) -> &'static str {
        match self {
            Self::Sm => "avatar-size-sm",
            Self::Default => "avatar-size-default",
            Self::Lg => "avatar-size-lg",
            Self::Xl => "avatar-size-xl",
        }
    }
}

/// The color treatment of a small status indicator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum AvatarBadgeVariant {
    #[default]
    Default,
    Success,
}

/// A passive status indicator shown on the Avatar's bottom inline edge.
#[derive(Default)]
pub struct AvatarBadge {
    variant: AvatarBadgeVariant,
    icon: Option<Icon>,
    monochrome: bool,
}

impl AvatarBadge {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn variant(mut self, variant: AvatarBadgeVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Add a glyph to medium and large status indicators.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Render the indicator and its glyph in grayscale.
    pub fn monochrome(mut self, monochrome: bool) -> Self {
        self.monochrome = monochrome;
        self
    }

    fn view(self, size: AvatarSize) -> View {
        let class = match self.variant {
            AvatarBadgeVariant::Default => "avatar-badge",
            AvatarBadgeVariant::Success => "avatar-badge avatar-badge-success",
        };
        let badge = View::new().class(if self.monochrome {
            format!("{class} avatar-badge-monochrome")
        } else {
            class.to_owned()
        });
        match self.icon.filter(|_| size != AvatarSize::Sm) {
            Some(icon) => badge.child(icon.size(8)),
            None => badge,
        }
    }
}

/// A count or icon at the end of an [`AvatarGroup`].
pub struct AvatarGroupCount {
    label: String,
    icon: Option<Icon>,
}

impl AvatarGroupCount {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            icon: None,
        }
    }

    /// Use an icon in place of the text count.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    fn view(self, size: AvatarSize) -> View {
        let class = format!("avatar-group-count {}", size.token());
        let count = View::new().class(avatar_class(size, &class));
        match self.icon {
            Some(icon) => count.child(icon.size(size.pixels() / 2)),
            None => count.child(Text::new(self.label).class("avatar-fallback")),
        }
    }
}

/// Display avatars with overlapping inline edges in source order.
pub struct AvatarGroup {
    avatars: Vec<Avatar>,
    compact_limit: Option<usize>,
    count: Option<AvatarGroupCount>,
    class: String,
    origin: crate::origin::Origin,
}

impl Default for AvatarGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            avatars: Default::default(),
            compact_limit: Default::default(),
            count: Default::default(),
            class: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

impl AvatarGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Keep the last avatars visible on compact screens. The count, if
    /// supplied, is independent of the number of visible portraits.
    pub fn compact_limit(mut self, limit: usize) -> Self {
        self.compact_limit = Some(limit);
        self
    }

    pub fn avatar(mut self, avatar: Avatar) -> Self {
        self.avatars.push(avatar);
        self
    }

    pub fn count(mut self, count: AvatarGroupCount) -> Self {
        self.count = Some(count);
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Component for AvatarGroup {}

impl LowerToTree for AvatarGroup {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let class = std::mem::take(&mut self.class);
        let mut group =
            View::new().class(format!("{} {class}", mikui_style::avatar::group().class));
        let portraits = self.avatars.len();
        let mut size = None;
        for avatar in self.avatars.drain(..) {
            let avatar_size = avatar.size.unwrap_or_default();
            size = Some(size.map_or(avatar_size, |current: AvatarSize| current.max(avatar_size)));
            group = group.child(avatar.size(avatar_size));
        }
        if let Some(count) = self.count.take() {
            group = group.child(count.view(size.unwrap_or_default()));
        }
        let id = group.lower_to_tree(tree, parent, registry)?;
        tree.set_presentation(id, mikui_style::avatar::group());
        tree.set_presentation(
            id,
            mikui_runtime::view_geometry::ElementAttributes(vec![(
                "data-slot",
                "avatar-group".into(),
            )]),
        );
        if let Some(count) = tree
            .get(id)
            .and_then(|node| node.children.get(portraits))
            .copied()
        {
            tree.set_presentation(count, mikui_runtime::view_geometry::LayeredBox);
        }
        if let Some(limit) = self.compact_limit {
            let leading = portraits.saturating_sub(limit);
            if leading > 0 {
                let outputs = tree.get(id).expect("just mounted").children[..leading].to_vec();
                tree.set_binding(
                    id,
                    super::view_input::ViewInput {
                        controls: Vec::new(),
                        interactive: Vec::new(),
                        focus: None,
                        drag_surface: None,
                        swipe_surface: None,
                        outputs,
                        interval: None,
                        projected_width: None,
                        observe_children: id,
                        projected_children: Vec::new(),
                        handle: resize_group,
                    },
                );
                tree.declare_ids::<crate::components::view_input::ViewInput>(id);
            }
        }
        Ok(id)
    }
}

fn resize_group(
    tree: &mut AppTree,
    id: NodeId,
    event: super::view_input::ViewEvent<'_>,
    width: f32,
) -> bool {
    if !matches!(event, super::view_input::ViewEvent::Resize) {
        return false;
    }
    let Some(input) = tree.binding::<super::view_input::ViewInput>(id) else {
        return false;
    };
    for portrait in input.outputs.clone() {
        if tree
            .get(portrait)
            .is_some_and(|node| node.parent == Some(id))
        {
            super::view::set_visible(
                tree,
                portrait,
                width >= mikui_style::avatar::group().expand_at,
            );
        }
    }
    true
}

fn avatar_class(size: AvatarSize, extra: &str) -> String {
    let units = size.pixels() / 4;
    format!(
        "avatar-shaped {} w-{units} h-{units} shrink-0 {extra}",
        size.token()
    )
}

/// Cross-platform `Avatar` (#582) — an image with a fallback (initials),
/// shadcn's `avatar.tsx` shape.
///
/// The portrait shows an image or fallback initials, with an optional
/// status badge. A caller-supplied image description takes precedence over
/// the initials. Decoding via
/// [`Image::from_encoded`] is synchronous, so omit [`Avatar::image`] on
/// decode failure.
pub struct Avatar {
    fallback: String,
    image: Option<Image>,
    size: Option<AvatarSize>,
    badge: Option<AvatarBadge>,
    class: String,
    origin: crate::origin::Origin,
}

impl Avatar {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(fallback: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            fallback: fallback.into(),
            image: None,
            size: None,
            badge: None,
            class: String::new(),
        }
    }

    /// Render this image instead of the fallback initials.
    pub fn image(mut self, image: Image) -> Self {
        self.image = Some(image);
        self
    }

    /// Use the themed circular Avatar presentation at this size.
    pub fn size(mut self, size: AvatarSize) -> Self {
        self.size = Some(size);
        self
    }

    /// Add a status indicator. Uses the default size unless one was specified.
    pub fn badge(mut self, badge: AvatarBadge) -> Self {
        self.badge = Some(badge);
        self
    }

    pub(super) fn button_content(mut self) -> Self {
        self.size = Some(self.size.unwrap_or_default());
        self
    }

    pub(super) fn name(&self) -> &str {
        self.image
            .as_ref()
            .and_then(Image::alternative_text)
            .unwrap_or(&self.fallback)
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
        let _origin = self.origin.enter();
        let class = std::mem::take(&mut self.class);
        let size = self
            .size
            .or_else(|| self.badge.as_ref().map(|_| AvatarSize::Default));
        let style = match size {
            Some(size) => avatar_class(size, &format!("avatar {class}")),
            None => format!("avatar {class}"),
        };
        let mut wrapper = View::new().class(style);
        let fallback = std::mem::take(&mut self.fallback);
        wrapper = match self.image.take() {
            Some(mut image) => {
                if image.alternative_text().is_none() {
                    image = image.alt(fallback);
                }
                if size.is_some() {
                    image = image.fit(mikui_runtime::ImageFit::Cover);
                }
                wrapper.child(image)
            }
            None => wrapper.child(Text::new(fallback).class("avatar-fallback")),
        };
        if let (Some(badge), Some(size)) = (self.badge.take(), size) {
            wrapper = wrapper.child(badge.view(size));
        }
        let id = wrapper.lower_to_tree(tree, parent, registry)?;
        if let Some(size) = size {
            tree.set_presentation(id, mikui_runtime::view_geometry::LayeredBox);
            if let Some(badge) = tree.get(id).and_then(|node| node.children.get(1)).copied() {
                let side = mikui_style::avatar::badge_side(size.pixels());
                tree.set_presentation(badge, mikui_runtime::view_geometry::CornerAdornment(side));
            }
        }
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::{access_semantics, snapshot::TreeSnapshot, AccessRole, NodeKind};

    fn assert_passive(node: &mikui_runtime::Node, role: AccessRole) {
        let semantics = access_semantics(node);
        assert_eq!(semantics.role, role);
        assert_eq!(semantics.name.as_deref(), Some("JD"));
        assert!(!semantics.focusable);
        assert!(semantics.actions.is_empty());
    }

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
        assert_eq!(fallback.class.raw(), "avatar-fallback");
        assert_passive(fallback, AccessRole::StaticText);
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
        assert_passive(child, AccessRole::Image);
        let encoded = serde_json::to_string(child).unwrap();
        assert_eq!(
            serde_json::from_str::<mikui_runtime::Node>(&encoded).unwrap(),
            *child
        );
        assert!(TreeSnapshot::of(app.tree())
            .to_json()
            .contains(r#""alt":"JD""#));
    }

    #[test]
    fn standalone_images_keep_the_legacy_shape_and_no_name() {
        let app = Mikui::new().child(Image::from_texture(mikui_runtime::TextureHandle(7), 12, 16));
        let image = app
            .tree()
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::Image(_)))
            .unwrap();
        let json = serde_json::to_string(image).unwrap();
        assert!(!json.contains(r#""alt""#));
        assert!(!TreeSnapshot::of(app.tree()).to_json().contains(r#""alt""#));
        let legacy: mikui_runtime::Node = serde_json::from_str(&json).unwrap();
        assert_eq!(legacy, *image);
        assert_eq!(access_semantics(&legacy).name, None);
    }

    #[test]
    fn avatar_carries_its_class_alongside_the_avatar_token() {
        let app = Mikui::new().child(Avatar::new("JD").class("h-10 w-10"));

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        assert_eq!(wrapper.class.raw(), "avatar h-10 w-10");
    }

    #[test]
    fn sized_avatar_button_preserves_the_portrait_and_action_names() {
        use crate::components::Button;
        let portrait =
            Image::from_texture(mikui_runtime::TextureHandle(7), 120, 160).alt("Jane Doe");
        let app = Mikui::new().child(
            Button::new("Account menu")
                .avatar_content(Avatar::new("JD").image(portrait).size(AvatarSize::Lg))
                .on_press(|| {}),
        );
        let tree = app.tree();
        let button = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        let avatar = tree.get(button.children[0]).unwrap();
        let image = tree.get(avatar.children[0]).unwrap();
        let action = access_semantics(button);
        assert_eq!(action.role, AccessRole::Button);
        assert_eq!(action.name.as_deref(), Some("Account menu"));
        assert!(action.focusable);
        assert_eq!(avatar.resolved.width, Some(10));
        assert_eq!(access_semantics(image).name.as_deref(), Some("Jane Doe"));
        assert!(
            matches!(&image.kind, NodeKind::Image(props) if props.fit == mikui_runtime::ImageFit::Cover)
        );
    }
}
