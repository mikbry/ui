use mikui_runtime::{
    AppTree, ClassParseError, ColorRole, IconDocument, IconImage, IconProps, NodeId, StyleClass,
};
use mikui_vector::Document;

// Re-exported so a caller building an `Icon` does not need a direct
// `mikui-runtime` dependency just to name these types.
pub use mikui_runtime::{IconColor, IconLabel};

/// The circles of a status icon, outermost first, as
/// `(diameter as a fraction of the icon's side, opacity)`, or `None` when
/// `image` is not a status icon.
///
/// For renderers that draw the status icon without a vector lane (Graphics
/// without the `slug` feature draws each circle as a fully rounded quad).
#[doc(hidden)]
pub use mikui_runtime::status_circles;

/// Side of the status icon in logical pixels: the diameter of the small status
/// dot of the default theme.
const STATUS_SIZE: u32 = 6;

/// Side of the status icon with a halo: the halo is 1.5 times the dot, so the
/// inner circle keeps the diameter of [`STATUS_SIZE`].
const STATUS_HALO_SIZE: u32 = 9;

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

/// Cross-platform `Icon` element (#1199): a square vector icon built from
/// `mikui-vector` data, with a size, a colour and an accessible name (or
/// "decorative"). This crate parses no SVG (#1250): an application turns SVG
/// source or a file into a [`Document`] with `mikui-svg` and passes it to
/// [`Icon::from_document`]; `mikui` exports its `parse_svg`.
///
/// Every renderer implements it from the same tree: Graphics draws vector
/// paths, Web an inline `<svg>`, Console one fallback glyph. See ADR 0015 for
/// the promotion process this follows (a leaf, like [`super::Image`]).
///
/// Icons by name need a bundled set and are not part of this element: the
/// vector data is always supplied by the caller (the status icons excepted,
/// which are built from paths in this crate's dependencies).
#[derive(Clone)]
pub struct Icon {
    class: String,
    props: Option<IconProps>,
    /// Whether [`Self::size`] was called.
    sized: bool,
    origin: crate::origin::Origin,
}

impl Icon {
    /// Build from vector data. Infallible: the data is already parsed, so
    /// there is no source text to reject. The author must choose `label`:
    /// [`IconLabel::Decorative`] or [`IconLabel::Named`].
    ///
    /// The default size is 16 logical pixels, the colour follows the text
    /// ([`IconColor::Text`]) and the Console fallback glyph is `'•'`.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn from_document(document: Document, label: IconLabel) -> Self {
        Self::from_image(IconImage::Document(IconDocument::new(document)), label)
    }

    #[cfg_attr(debug_assertions, track_caller)]
    fn from_image(image: IconImage, label: IconLabel) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            class: String::new(),
            props: Some(IconProps {
                image,
                size: 16,
                color: IconColor::Text,
                label,
                fallback: '\u{2022}',
            }),
            sized: false,
        }
    }

    /// A status icon: a filled circle painted with the colour token of
    /// `status`, 6 logical pixels wide, with `'\u{25CF}'` as the Console
    /// fallback glyph. It is typed data ([`IconImage::Status`]), so this
    /// cannot fail. The usual setters (`size`, `fallback`, `class`) still apply.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn status(status: IconStatus, label: IconLabel) -> Self {
        Self::status_from(false, STATUS_SIZE, status, label)
    }

    /// [`Icon::status`] with a halo: a ring at 1.5 times the circle's diameter,
    /// painted with the same colour at 35 % opacity. The default size is 9
    /// logical pixels, so the circle itself keeps the diameter of
    /// [`Icon::status`].
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn status_with_halo(status: IconStatus, label: IconLabel) -> Self {
        Self::status_from(true, STATUS_HALO_SIZE, status, label)
    }

    #[cfg_attr(debug_assertions, track_caller)]
    fn status_from(halo: bool, size: u32, status: IconStatus, label: IconLabel) -> Self {
        Self::from_image(IconImage::Status { halo }, label)
            .size(size)
            .role(status.role())
            .fallback('\u{25CF}')
    }

    fn props_mut(&mut self) -> &mut IconProps {
        self.props
            .as_mut()
            .expect("Icon: setter called after lower_to_tree")
    }

    /// Side of the square box in logical pixels.
    pub fn size(mut self, size: u32) -> Self {
        self.props_mut().size = size;
        self.sized = true;
        self
    }

    /// `size` for an icon that was given none, by [`Self::size`] or by a
    /// `size-` class.
    pub(super) fn default_size(self, size: u32) -> Self {
        if self.sized || self.class.contains("size-") {
            self
        } else {
            self.size(size)
        }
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
        let _origin = self.origin.enter();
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

/// Reusable stroke geometry shared by components and acceptance fixtures.
pub mod glyph {
    use mikui_vector::{
        Affine2, Bounds, Document, FillRule, LineCap, LineJoin, Paint, PathCommand, Shape, Stroke,
        Vec2, VectorPath, ViewBox,
    };

    /// A square stroked-icon document built directly from paths: a `view`-unit
    /// box, one shape holding `subpaths` as open polylines (points in the
    /// y-down space an icon is drawn in; stored y-up, as `mikui-svg` stores
    /// them), stroked with `currentColor`, `width` wide, round caps and joins.
    /// No fill.
    pub fn stroked_document(view: f32, width: f32, subpaths: &[&[(f32, f32)]]) -> Document {
        let mut commands = Vec::new();
        let (mut min_x, mut min_y) = (f32::INFINITY, f32::INFINITY);
        let (mut max_x, mut max_y) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        for subpath in subpaths {
            for (index, &(x, y)) in subpath.iter().enumerate() {
                let point = Vec2::new(x, -y);
                min_x = min_x.min(point.x);
                min_y = min_y.min(point.y);
                max_x = max_x.max(point.x);
                max_y = max_y.max(point.y);
                commands.push(if index == 0 {
                    PathCommand::MoveTo(point)
                } else {
                    PathCommand::LineTo(point)
                });
            }
        }
        let mut stroke = Stroke::new(width);
        stroke.cap = LineCap::Round;
        stroke.join = LineJoin::Round;
        Document {
            width: None,
            height: None,
            view_box: Some(ViewBox {
                min_x: 0.0,
                min_y: 0.0,
                width: view,
                height: view,
            }),
            shapes: vec![Shape {
                path: VectorPath {
                    commands,
                    fill: FillRule::NonZero,
                    // The y-flip of the identity: `-0.0` entries.
                    transform: Affine2 {
                        a: 1.0,
                        b: -0.0,
                        c: -0.0,
                        d: 1.0,
                        tx: 0.0,
                        ty: -0.0,
                    },
                    bounds: Bounds::new(Vec2::new(min_x, min_y), Vec2::new(max_x, max_y)),
                },
                fill: None,
                fill_path: None,
                stroke: Some((stroke, Paint::CurrentColor { opacity: 1.0 })),
            }],
        }
    }

    /// A 24-unit stroked check mark, `stroke="currentColor"`, round caps and joins.
    pub fn check_document() -> Document {
        stroked_document(24.0, 2.0, &[&[(20.0, 6.0), (9.0, 17.0), (4.0, 12.0)]])
    }

    /// A 24-unit stroked cross, same style as [`check_document`].
    pub fn cross_document() -> Document {
        stroked_document(
            24.0,
            2.0,
            &[&[(18.0, 6.0), (6.0, 18.0)], &[(6.0, 6.0), (18.0, 18.0)]],
        )
    }

    /// A chevron that points up or down, as [`chevron_document`] does sideways.
    pub fn chevron_vertical_document(up: bool) -> Document {
        let path = if up {
            [(18., 15.), (12., 9.), (6., 15.)]
        } else {
            [(6., 9.), (12., 15.), (18., 9.)]
        };
        stroked_document(24., 2., &[&path])
    }

    pub fn chevron_document(left: bool) -> Document {
        let path = if left {
            [(15., 18.), (9., 12.), (15., 6.)]
        } else {
            [(9., 18.), (15., 12.), (9., 6.)]
        };
        stroked_document(24., 2., &[&path])
    }
}

/// The one tree the three renderers' acceptance tests share (#1199): a text
/// label, a named check icon that follows the text colour, and a decorative
/// cross icon painted with the destructive token.
#[doc(hidden)]
pub mod fixture {
    pub use super::glyph::{check_document, cross_document, stroked_document};
    use super::{Icon, IconLabel, IconStatus};
    use crate::components::{Mikui, Text, View};
    use mikui_runtime::ColorRole;

    /// The accessible name of the fixture's named icon.
    pub const NAMED: &str = "Saved";
    /// The side, in logical pixels, of the fixture's named icon.
    pub const NAMED_SIZE: u32 = 24;
    /// The side, in logical pixels, of the fixture's decorative icon.
    pub const DECORATIVE_SIZE: u32 = 16;

    /// The shared acceptance-1 tree: `View(Text, named Icon, decorative Icon)`.
    pub fn icon_fixture_tree() -> Mikui {
        let named = Icon::from_document(check_document(), IconLabel::Named(NAMED.into()))
            .size(NAMED_SIZE)
            .fallback('\u{2713}')
            .class("mikui-fixture-named");
        let decorative = Icon::from_document(cross_document(), IconLabel::Decorative)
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

    fn check_image() -> IconImage {
        IconImage::Document(IconDocument::new(check_document()))
    }

    #[test]
    fn the_check_and_cross_documents_are_stroked_with_the_current_colour() {
        for document in [check_document(), cross_document()] {
            let icon = Icon::from_document(document.clone(), IconLabel::Decorative);
            assert!(icon.props.is_some());
            let shape = &document.shapes[0];
            assert!(shape.fill.is_none() && shape.stroke.is_some());
            assert!(matches!(
                shape.stroke,
                Some((_, mikui_vector::Paint::CurrentColor { opacity })) if opacity == 1.0
            ));
        }
    }

    #[test]
    fn icon_from_document_takes_any_document_without_parsing() {
        let empty = Document {
            width: None,
            height: None,
            view_box: None,
            shapes: vec![],
        };
        let app = Mikui::new().child(Icon::from_document(empty.clone(), IconLabel::Decorative));
        assert_eq!(first_icon(&app).image, IconImage::Document(empty.into()));
    }

    #[test]
    fn icon_lowers_to_an_icon_element_carrying_its_props_and_class() {
        let app = Mikui::new().child(
            Icon::from_document(check_document(), IconLabel::Named("Done".into()))
                .size(20)
                .role(ColorRole::MutedForeground)
                .fallback('v')
                .class("mt-1"),
        );
        let icon = first_icon(&app);
        assert_eq!(icon.image, check_image());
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
        let app = Mikui::new().child(Icon::from_document(check_document(), IconLabel::Decorative));
        let icon = first_icon(&app);
        assert_eq!(icon.color, IconColor::Text);
        assert_eq!(icon.fallback, '\u{2022}');
        assert_eq!(icon.size, 16);
    }

    #[test]
    fn status_circles_describe_the_status_images_and_nothing_else() {
        assert_eq!(
            status_circles(&IconImage::Status { halo: false }),
            Some(&[(1.0, 1.0)][..])
        );
        assert_eq!(
            status_circles(&IconImage::Status { halo: true }),
            Some(&[(1.0, 0.35), (2.0 / 3.0, 1.0)][..])
        );
        assert_eq!(status_circles(&check_image()), None);
    }

    #[test]
    fn the_status_documents_hold_one_circle_and_a_halo_with_a_circle() {
        let plain = mikui_runtime::status_document(false);
        let halo = mikui_runtime::status_document(true);
        assert_eq!(plain.shapes.len(), 1);
        assert_eq!(halo.shapes.len(), 2);
        assert!(plain.shapes.iter().chain(&halo.shapes).all(|shape| {
            shape.stroke.is_none()
                && matches!(shape.fill, Some(mikui_vector::Paint::CurrentColor { .. }))
        }));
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
            assert_eq!(icon.image, IconImage::Status { halo: false });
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
        assert_eq!(icon.image, IconImage::Status { halo: true });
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
