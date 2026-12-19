use mikui_runtime::{AppTree, ClassParseError, ColorRole, IconProps, NodeId, StyleClass};

// Re-exported so a caller building an `Icon` does not need a direct
// `mikui-runtime` or `mikui-vector2d-svg` dependency just to name these types.
pub use mikui_runtime::{IconColor, IconLabel};
pub use mikui_vector2d_svg::SvgError;

/// Source of the status icon: a filled circle in a 16-unit box, painted with
/// the colour the element resolves (`currentColor`).
const STATUS_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="8" fill="currentColor"/></svg>"#;

/// Source of the status icon with a halo: the same circle (radius 8) in a
/// 24-unit box, behind an outer circle of 1.5 times its radius painted at 35 %
/// opacity.
const STATUS_HALO_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="12" fill="currentColor" opacity="0.35"/><circle cx="12" cy="12" r="8" fill="currentColor"/></svg>"#;

/// Side of the status icon in logical pixels: the diameter of the small status
/// dot of the default theme.
const STATUS_SIZE: u32 = 6;

/// Side of the status icon with a halo: the halo is 1.5 times the dot, so the
/// inner circle keeps the diameter of [`STATUS_SIZE`].
const STATUS_HALO_SIZE: u32 = 9;

/// The circles of a status icon source, outermost first, as
/// `(diameter as a fraction of the icon's side, opacity)`, or `None` when
/// `source` is not one of the status icon sources.
///
/// For renderers that draw the status icon without a vector lane (Graphics
/// without the `slug` feature draws each circle as a fully rounded quad).
#[doc(hidden)]
pub fn status_circles(source: &str) -> Option<&'static [(f32, f32)]> {
    if source == STATUS_SVG {
        Some(&[(1.0, 1.0)])
    } else if source == STATUS_HALO_SVG {
        Some(&[(1.0, 0.35), (2.0 / 3.0, 1.0)])
    } else {
        None
    }
}

/// The state a status icon (see [`Icon::status`]) shows. Each state is a
/// colour token; what a state means in a given product is decided by the
/// caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum IconStatus {
    /// The success colour.
    Ok,
    /// The warning colour.
    Warn,
    /// The destructive colour.
    Danger,
    /// The muted foreground colour.
    Neutral,
}

impl IconStatus {
    /// The colour role the status icon is painted with.
    pub fn role(self) -> ColorRole {
        match self {
            Self::Ok => ColorRole::Success,
            Self::Warn => ColorRole::Warning,
            Self::Danger => ColorRole::Destructive,
            Self::Neutral => ColorRole::MutedForeground,
        }
    }
}

use super::{Component, LowerToTree, LoweringRegistry};

/// Cross-platform `Icon` element (#1199): a square vector icon built from SVG
/// source, with a size, a colour and an accessible name (or "decorative").
///
/// Every renderer implements it from the same tree: Graphics draws vector
/// paths, Web an inline `<svg>`, Console one fallback glyph. See ADR 0015 for
/// the promotion process this follows (a leaf, like [`super::Image`]).
///
/// Icons by name need a bundled set and are not part of this element: the
/// source is always supplied by the caller.
pub struct Icon {
    class: String,
    props: Option<IconProps>,
}

impl Icon {
    /// Build from SVG source in the subset `mikui-vector2d-svg` accepts. The
    /// source is parsed once here, so anything outside the subset fails at
    /// construction rather than surfacing at render time. The author must
    /// choose `label`: [`IconLabel::Decorative`] or [`IconLabel::Named`].
    ///
    /// The default size is 16 logical pixels, the colour follows the text
    /// ([`IconColor::Text`]) and the Console fallback glyph is `'•'`.
    pub fn svg(source: impl Into<String>, label: IconLabel) -> Result<Self, SvgError> {
        let source = source.into();
        mikui_vector2d_svg::parse_svg(&source)?;
        Ok(Self {
            class: String::new(),
            props: Some(IconProps {
                source,
                size: 16,
                color: IconColor::Text,
                label,
                fallback: '\u{2022}',
            }),
        })
    }

    /// A status icon: a filled circle painted with the colour token of
    /// `status`, 6 logical pixels wide, with `'\u{25CF}'` as the Console
    /// fallback glyph. The source is crate-owned, so this cannot fail. The
    /// usual setters (`size`, `fallback`, `class`) still apply.
    pub fn status(status: IconStatus, label: IconLabel) -> Self {
        Self::status_from(STATUS_SVG, STATUS_SIZE, status, label)
    }

    /// [`Icon::status`] with a halo: a ring at 1.5 times the circle's diameter,
    /// painted with the same colour at 35 % opacity. The default size is 9
    /// logical pixels, so the circle itself keeps the diameter of
    /// [`Icon::status`].
    pub fn status_with_halo(status: IconStatus, label: IconLabel) -> Self {
        Self::status_from(STATUS_HALO_SVG, STATUS_HALO_SIZE, status, label)
    }

    fn status_from(source: &str, size: u32, status: IconStatus, label: IconLabel) -> Self {
        let mut icon = Self::svg(source, label).expect("the status icon source is in the subset");
        icon = icon.size(size).role(status.role()).fallback('\u{25CF}');
        icon
    }

    fn props_mut(&mut self) -> &mut IconProps {
        self.props
            .as_mut()
            .expect("Icon: setter called after lower_to_tree")
    }

    /// Side of the square box in logical pixels.
    pub fn size(mut self, size: u32) -> Self {
        self.props_mut().size = size;
        self
    }

    /// Choose [`IconColor::Text`] (the default) or a token.
    pub fn color(mut self, color: IconColor) -> Self {
        self.props_mut().color = color;
        self
    }

    /// Shorthand for `.color(IconColor::Role(role))`.
    pub fn role(self, role: ColorRole) -> Self {
        self.color(IconColor::Role(role))
    }

    /// The glyph the Console renderer shows in one cell.
    pub fn fallback(mut self, fallback: char) -> Self {
        self.props_mut().fallback = fallback;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn class_name(&self) -> &str {
        &self.class
    }
}

impl Component for Icon {}

impl LowerToTree for Icon {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let class = std::mem::take(&mut self.class);
        let props = self
            .props
            .take()
            .expect("Icon: lower_to_tree called more than once");
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(tree.push_icon_unchecked(parent, props, style))
    }
}

/// The one tree the three renderers' acceptance tests share (#1199): a text
/// label, a named check icon that follows the text colour, and a decorative
/// cross icon painted with the destructive token.
#[doc(hidden)]
pub mod fixture {
    use super::{Icon, IconLabel, IconStatus};
    use crate::components::{Mikui, Text, View};
    use mikui_runtime::ColorRole;

    /// A 24-unit stroked check mark, `stroke="currentColor"`, round caps and joins.
    pub const CHECK_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#;
    /// A 24-unit stroked cross, same style as [`CHECK_SVG`].
    pub const CROSS_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18M6 6l12 12"/></svg>"#;
    /// The accessible name of the fixture's named icon.
    pub const NAMED: &str = "Saved";
    /// The side, in logical pixels, of the fixture's named icon.
    pub const NAMED_SIZE: u32 = 24;
    /// The side, in logical pixels, of the fixture's decorative icon.
    pub const DECORATIVE_SIZE: u32 = 16;

    /// The shared acceptance-1 tree: `View(Text, named Icon, decorative Icon)`.
    pub fn icon_fixture_tree() -> Mikui {
        let named = Icon::svg(CHECK_SVG, IconLabel::Named(NAMED.into()))
            .expect("fixture svg is in the subset")
            .size(NAMED_SIZE)
            .fallback('\u{2713}')
            .class("mikui-fixture-named");
        let decorative = Icon::svg(CROSS_SVG, IconLabel::Decorative)
            .expect("fixture svg is in the subset")
            .size(DECORATIVE_SIZE)
            .role(ColorRole::Destructive)
            .fallback('x')
            .class("mikui-fixture-decorative");
        Mikui::new().child(
            View::new()
                .class("flex-col gap-2")
                .child(Text::new("Status"))
                .child(named)
                .child(decorative),
        )
    }

    /// The four states of the status icon, in tree order.
    pub const STATUS_STATES: [IconStatus; 4] = [
        IconStatus::Ok,
        IconStatus::Warn,
        IconStatus::Danger,
        IconStatus::Neutral,
    ];

    /// The shared acceptance-1 tree of the status icon (#1200): a `View` with
    /// one status icon per state of [`STATUS_STATES`], then the `Ok` state
    /// again with a halo (five icons, all named after their state).
    pub fn status_icon_fixture_tree() -> Mikui {
        let mut view = View::new().class("flex-row gap-2");
        for status in STATUS_STATES {
            view = view.child(Icon::status(
                status,
                IconLabel::Named(format!("{status:?}")),
            ));
        }
        view = view.child(Icon::status_with_halo(
            IconStatus::Ok,
            IconLabel::Named("Ok with halo".into()),
        ));
        Mikui::new().child(view)
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::*;
    use super::*;
    use crate::components::{Mikui, View};
    use mikui_runtime::NodeKind;

    fn first_icon(app: &Mikui) -> IconProps {
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Icon(icon) = &node.kind else {
            panic!("expected Icon")
        };
        icon.clone()
    }

    #[test]
    fn the_subset_check_and_cross_sources_parse() {
        assert!(Icon::svg(CHECK_SVG, IconLabel::Decorative).is_ok());
        assert!(Icon::svg(CROSS_SVG, IconLabel::Decorative).is_ok());
    }

    #[test]
    fn acceptance_1_icon_svg_rejects_a_source_outside_the_subset_with_the_typed_error() {
        let script = r#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
        assert!(matches!(
            Icon::svg(script, IconLabel::Decorative),
            Err(SvgError::UnsupportedElement(name)) if name == "script"
        ));
        assert!(matches!(
            Icon::svg("not xml", IconLabel::Decorative),
            Err(SvgError::Xml(_))
        ));
    }

    #[test]
    fn icon_lowers_to_an_icon_element_carrying_its_props_and_class() {
        let app = Mikui::new().child(
            Icon::svg(CHECK_SVG, IconLabel::Named("Done".into()))
                .unwrap()
                .size(20)
                .role(ColorRole::MutedForeground)
                .fallback('v')
                .class("mt-1"),
        );
        let icon = first_icon(&app);
        assert_eq!(icon.source, CHECK_SVG);
        assert_eq!(icon.size, 20);
        assert_eq!(icon.color, IconColor::Role(ColorRole::MutedForeground));
        assert_eq!(icon.label, IconLabel::Named("Done".into()));
        assert_eq!(icon.fallback, 'v');
        let root = app.tree().get(app.tree().root()).unwrap();
        assert_eq!(
            app.tree().get(root.children[0]).unwrap().class.raw(),
            "mt-1"
        );
    }

    #[test]
    fn icon_defaults_follow_the_text_colour_with_a_bullet_fallback() {
        let app = Mikui::new().child(Icon::svg(CHECK_SVG, IconLabel::Decorative).unwrap());
        let icon = first_icon(&app);
        assert_eq!(icon.color, IconColor::Text);
        assert_eq!(icon.fallback, '\u{2022}');
        assert_eq!(icon.size, 16);
    }

    #[test]
    fn status_circles_describe_the_status_sources_and_nothing_else() {
        assert_eq!(status_circles(STATUS_SVG), Some(&[(1.0, 1.0)][..]));
        assert_eq!(
            status_circles(STATUS_HALO_SVG),
            Some(&[(1.0, 0.35), (2.0 / 3.0, 1.0)][..])
        );
        assert_eq!(status_circles(fixture::CHECK_SVG), None);
    }

    #[test]
    fn the_status_sources_parse() {
        assert!(mikui_vector2d_svg::parse_svg(STATUS_SVG).is_ok());
        assert!(mikui_vector2d_svg::parse_svg(STATUS_HALO_SVG).is_ok());
    }

    #[test]
    fn acceptance_1_each_status_sets_its_colour_role_size_and_console_glyph() {
        for (status, role) in [
            (IconStatus::Ok, ColorRole::Success),
            (IconStatus::Warn, ColorRole::Warning),
            (IconStatus::Danger, ColorRole::Destructive),
            (IconStatus::Neutral, ColorRole::MutedForeground),
        ] {
            let app = Mikui::new().child(Icon::status(status, IconLabel::Decorative));
            let icon = first_icon(&app);
            assert_eq!(icon.color, IconColor::Role(role), "{status:?}");
            assert_eq!(icon.size, 6);
            assert_eq!(icon.fallback, '\u{25CF}');
            assert_eq!(icon.source, STATUS_SVG);
        }
    }

    #[test]
    fn acceptance_1_the_halo_status_keeps_the_circle_diameter_and_takes_the_setters() {
        let app = Mikui::new().child(
            Icon::status_with_halo(IconStatus::Warn, IconLabel::Decorative)
                .fallback('o')
                .class("mt-1"),
        );
        let icon = first_icon(&app);
        assert_eq!(icon.source, STATUS_HALO_SVG);
        assert_eq!(icon.size, 9);
        assert_eq!(icon.color, IconColor::Role(ColorRole::Warning));
        assert_eq!(icon.fallback, 'o');
        let root = app.tree().get(app.tree().root()).unwrap();
        assert_eq!(
            app.tree().get(root.children[0]).unwrap().class.raw(),
            "mt-1"
        );
    }

    #[test]
    fn acceptance_1_the_status_fixture_tree_holds_four_states_and_a_halo() {
        let app = status_icon_fixture_tree();
        let tree = app.tree();
        let view = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        let roles: Vec<_> = view
            .children
            .iter()
            .map(|id| match &tree.get(*id).unwrap().kind {
                NodeKind::Icon(icon) => icon.color,
                other => panic!("expected Icon, got {other:?}"),
            })
            .collect();
        assert_eq!(
            roles,
            [
                IconColor::Role(ColorRole::Success),
                IconColor::Role(ColorRole::Warning),
                IconColor::Role(ColorRole::Destructive),
                IconColor::Role(ColorRole::MutedForeground),
                IconColor::Role(ColorRole::Success),
            ]
        );
    }

    #[test]
    fn the_fixture_tree_holds_a_text_a_named_icon_and_a_decorative_icon() {
        let app = icon_fixture_tree();
        let tree = app.tree();
        let view = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        assert!(matches!(view.kind, NodeKind::View(_)));
        let kinds: Vec<_> = view
            .children
            .iter()
            .map(|id| &tree.get(*id).unwrap().kind)
            .collect();
        assert!(matches!(kinds[0], NodeKind::Text(_)));
        assert!(matches!(kinds[1], NodeKind::Icon(i) if i.size == NAMED_SIZE));
        assert!(matches!(kinds[2], NodeKind::Icon(i) if i.label == IconLabel::Decorative));
        let _ = View::new();
    }
}
