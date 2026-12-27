//! Pagination built from a navigation landmark, a list, and native links.
use crate::{
    components::{
        icon::glyph,
        view_input::{link_view, InlineElement, Passive},
        Component, Icon, IconLabel, LowerToTree, LoweringRegistry,
    },
    headless::pagination::{Destination, LinkKind},
};
use mikui_runtime::{
    tree::Retired,
    view_geometry::{ElementAttributes, FollowChildVisibility, InlinePadding, ViewGeometry},
    AccessRole, AccessSemantics, AppTree, ButtonSize, ClassParseError, Direction, NodeId,
    StyleClass, TextVariant,
};
use mikui_style::element::MirrorInRtl;
use mikui_style::{
    element::{HoverFill, IntrinsicWidth},
    pagination::{self as style, LinkRecipe, PaginationRecipe},
};

/// One authored page or adjacent-page link.
pub struct PaginationLink {
    target: Destination,
    size: ButtonSize,
}

impl PaginationLink {
    pub fn new(label: impl Into<String>, href: impl Into<String>) -> Self {
        Self::destination(LinkKind::Page, label.into(), href.into(), ButtonSize::Icon)
    }

    pub fn previous(href: impl Into<String>, text: impl Into<String>) -> Self {
        Self::destination(
            LinkKind::Previous,
            text.into(),
            href.into(),
            ButtonSize::Default,
        )
    }

    pub fn next(href: impl Into<String>, text: impl Into<String>) -> Self {
        Self::destination(
            LinkKind::Next,
            text.into(),
            href.into(),
            ButtonSize::Default,
        )
    }

    fn destination(kind: LinkKind, label: String, href: String, size: ButtonSize) -> Self {
        Self {
            target: Destination {
                kind,
                label,
                href,
                accessible_name: None,
                current: false,
                disabled: false,
                new_tab: false,
            },
            size,
        }
    }

    pub fn current(mut self, current: bool) -> Self {
        self.target.current = current;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.target.disabled = disabled;
        self
    }

    pub fn accessible_name(mut self, name: impl Into<String>) -> Self {
        self.target.accessible_name = Some(name.into());
        self
    }

    pub fn new_tab(mut self, new_tab: bool) -> Self {
        self.target.new_tab = new_tab;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }
}

enum Item {
    Link(PaginationLink),
    Ellipsis,
}

/// A navigation landmark containing authored page destinations in order.
/// The application decides which page is current and supplies each URL.
pub struct PaginationLinks {
    items: Vec<Item>,
    class: String,
    name: String,
    direction: Option<Direction>,
    inline: bool,
    retired: Retired,
    origin: crate::origin::Origin,
}

impl Default for PaginationLinks {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            items: vec![],
            class: String::new(),
            name: "pagination".into(),
            direction: None,
            inline: false,
            retired: Retired::default(),
        }
    }
}

impl PaginationLinks {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn link(mut self, link: PaginationLink) -> Self {
        self.items.push(Item::Link(link));
        self
    }

    pub fn page(self, label: impl Into<String>, href: impl Into<String>, current: bool) -> Self {
        self.link(PaginationLink::new(label, href).current(current))
    }

    pub fn previous(self, href: impl Into<String>, text: impl Into<String>) -> Self {
        self.link(PaginationLink::previous(href, text))
    }

    pub fn next(self, href: impl Into<String>, text: impl Into<String>) -> Self {
        self.link(PaginationLink::next(href, text))
    }

    pub fn ellipsis(mut self) -> Self {
        self.items.push(Item::Ellipsis);
        self
    }

    pub fn direction(mut self, direction: Direction) -> Self {
        self.direction = Some(direction);
        self
    }

    /// Use the link row's intrinsic width when placed beside another control.
    pub fn inline(mut self) -> Self {
        self.inline = true;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn accessible_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }
}

impl Component for PaginationLinks {}

impl LowerToTree for PaginationLinks {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let recipe = style::pagination();
        let class = StyleClass::from_str(format!("{} {}", recipe.root, self.class));
        let authored = class.parse()?;
        let full_width = !self.inline && authored.width.is_none();
        let items = std::mem::take(&mut self.items);
        let name = &self.name;
        let direction = self.direction;
        self.retired.edit(tree, |tree| {
            let root = tree.push_view_unchecked(parent, class);
            tree.set_direction(root, direction);
            tree.set_presentation(
                root,
                ElementAttributes(vec![
                    ("data-slot", "pagination".into()),
                    ("role", "navigation".into()),
                    ("aria-label", name.clone()),
                ]),
            );
            tree.set_presentation(
                root,
                AccessSemantics {
                    role: AccessRole::Navigation,
                    name: Some(name.clone()),
                    ..Default::default()
                },
            );
            tree.set_presentation(
                root,
                ViewGeometry {
                    full_width,
                    ..Default::default()
                },
            );
            let content = tree.push_view(root, recipe.row)?;
            tree.set_presentation(content, Passive);
            tree.set_presentation(
                content,
                ElementAttributes(vec![
                    ("data-slot", "pagination-content".into()),
                    ("role", "list".into()),
                ]),
            );
            tree.set_presentation(
                content,
                ViewGeometry {
                    gap: Some(recipe.gap),
                    ..Default::default()
                },
            );
            for item in items {
                let wrapper = tree.push_view(content, recipe.item)?;
                tree.set_presentation(wrapper, Passive);
                tree.set_presentation(
                    wrapper,
                    ElementAttributes(vec![
                        ("data-slot", "pagination-item".into()),
                        ("role", "listitem".into()),
                    ]),
                );
                match item {
                    Item::Link(link) => lower_link(tree, wrapper, registry, link, &recipe)?,
                    Item::Ellipsis => lower_ellipsis(tree, wrapper, registry, &recipe)?,
                }
            }
            Ok(root)
        })
    }
}

fn lower_link(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    link: PaginationLink,
    layout: &PaginationRecipe,
) -> Result<(), ClassParseError> {
    let target = &link.target;
    let adjacent = target.kind.direction();
    let recipe = style::link(link.size.as_str(), target.current, adjacent.is_some());
    let id = tree.push_view(parent, &recipe.class)?;
    let disabled = target.disabled || tree.inherits_disabled(id);
    let mut attrs = vec![
        ("data-slot", "pagination-link".into()),
        ("data-active", target.current.to_string()),
        ("data-size", link.size.as_str().into()),
        ("aria-label", target.name().into()),
    ];
    if let Some(direction) = adjacent {
        attrs.push(("data-direction", direction.into()));
    }
    if target.current {
        attrs.push(("aria-current", "page".into()));
    }
    if disabled {
        attrs.extend([
            ("role", "link".into()),
            ("aria-disabled", "true".into()),
            ("tabindex", "-1".into()),
        ]);
        tree.set_presentation(id, Passive);
        tree.set_presentation(
            id,
            AccessSemantics {
                role: AccessRole::Link,
                name: Some(target.name().into()),
                disabled: true,
                ..Default::default()
            },
        );
        tree.declare_opacity(id, recipe.disabled_opacity);
    } else {
        attrs.push(("tabindex", "0".into()));
        link_view(tree, id, target.name(), &target.href, target.new_tab);
        tree.set_presentation(id, HoverFill(recipe.hover));
    }
    tree.set_presentation(id, ElementAttributes(attrs));
    tree.set_presentation(id, recipe.surface);
    tree.set_presentation(
        id,
        ViewGeometry {
            height: Some(recipe.height),
            padding_inline: Some(recipe.padding),
            gap: Some(recipe.gap),
            ..Default::default()
        },
    );
    if adjacent.is_some() && recipe.icon_padding != recipe.padding {
        let (start, end) = if target.kind == LinkKind::Previous {
            (recipe.icon_padding, recipe.padding)
        } else {
            (recipe.padding, recipe.icon_padding)
        };
        tree.set_presentation(id, InlinePadding { start, end });
    }
    if let Some(width) = recipe.width {
        tree.set_presentation(id, IntrinsicWidth(width));
    }
    if target.kind == LinkKind::Previous {
        chevron(tree, id, registry, target.kind, recipe.icon)?;
    }
    if adjacent.is_none() {
        label(tree, id, &target.label, &recipe)?;
    } else if recipe.width.is_none() && !target.label.is_empty() {
        let holder = tree.push_view(id, layout.item)?;
        tree.set_presentation(holder, FollowChildVisibility);
        tree.set_presentation(holder, InlineElement::Span);
        tree.set_presentation(holder, Passive);
        let responsive = tree.push_view(holder, layout.responsive_label)?;
        tree.set_presentation(responsive, ViewGeometry::default());
        tree.set_presentation(responsive, InlineElement::Span);
        tree.set_presentation(responsive, Passive);
        label(tree, responsive, &target.label, &recipe)?;
    }
    if target.kind == LinkKind::Next {
        chevron(tree, id, registry, target.kind, recipe.icon)?;
    }
    Ok(())
}

fn label(
    tree: &mut AppTree,
    parent: NodeId,
    text: &str,
    recipe: &LinkRecipe,
) -> Result<(), ClassParseError> {
    let id = tree.push_text(parent, text, TextVariant::Body, recipe.label)?;
    tree.set_presentation(id, InlineElement::Span);
    tree.set_presentation(id, Passive);
    tree.set_presentation(
        id,
        ElementAttributes(vec![("data-slot", "pagination-label".into())]),
    );
    Ok(())
}

fn chevron(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    kind: LinkKind,
    size: u32,
) -> Result<(), ClassParseError> {
    let previous = kind == LinkKind::Previous;
    let fallback_left = previous ^ (tree.direction(parent) == Direction::Rtl);
    let id = Icon::from_document(glyph::chevron_document(previous), IconLabel::Decorative)
        .size(size)
        .fallback(if fallback_left { '‹' } else { '›' })
        .lower_to_tree(tree, parent, registry)?;
    tree.set_presentation(id, MirrorInRtl);
    tree.set_presentation(
        id,
        ElementAttributes(vec![
            ("data-slot", "pagination-chevron".into()),
            (
                "data-icon",
                if previous {
                    "inline-start"
                } else {
                    "inline-end"
                }
                .into(),
            ),
        ]),
    );
    Ok(())
}

fn lower_ellipsis(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    recipe: &PaginationRecipe,
) -> Result<(), ClassParseError> {
    let id = tree.push_view(parent, &recipe.ellipsis)?;
    tree.set_presentation(
        id,
        ViewGeometry {
            height: Some(recipe.ellipsis_size),
            ..Default::default()
        },
    );
    tree.set_presentation(id, IntrinsicWidth(recipe.ellipsis_size));
    tree.set_presentation(id, InlineElement::Span);
    tree.set_presentation(id, Passive);
    tree.set_presentation(
        id,
        ElementAttributes(vec![
            ("data-slot", "pagination-ellipsis".into()),
            ("aria-hidden", "true".into()),
        ]),
    );
    let dots = glyph::stroked_document(
        24.,
        4.,
        &[
            &[(5., 12.), (5.01, 12.)],
            &[(12., 12.), (12.01, 12.)],
            &[(19., 12.), (19.01, 12.)],
        ],
    );
    Icon::from_document(dots, IconLabel::Decorative)
        .size(recipe.ellipsis_icon)
        .fallback('…')
        .lower_to_tree(tree, id, registry)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::headless::link::Link;
    use mikui_runtime::NodeKind;

    fn mount(mut pagination: PaginationLinks) -> (AppTree, NodeId) {
        let mut tree = AppTree::new();
        let parent = tree.root();
        let root = pagination
            .lower_to_tree(&mut tree, parent, &LoweringRegistry::with_defaults())
            .unwrap();
        (tree, root)
    }

    fn attribute<'a>(tree: &'a AppTree, id: NodeId, key: &str) -> Option<&'a str> {
        tree.presentation::<ElementAttributes>(id)?
            .0
            .iter()
            .find_map(|(name, value)| (*name == key).then_some(value.as_str()))
    }

    fn entries(tree: &AppTree, root: NodeId) -> Vec<NodeId> {
        let content = tree.get(root).unwrap().children[0];
        assert_eq!(attribute(tree, content, "role"), Some("list"));
        tree.get(content)
            .unwrap()
            .children
            .iter()
            .map(|&id| {
                assert_eq!(attribute(tree, id, "role"), Some("listitem"));
                tree.get(id).unwrap().children[0]
            })
            .collect()
    }

    #[test]
    fn current_links_remain_native_and_disabled_and_ellipsis_do_not_navigate() {
        let (tree, root) = mount(
            PaginationLinks::new()
                .accessible_name("Search results pages")
                .link(
                    PaginationLink::new("2", "#page-2")
                        .current(true)
                        .size(ButtonSize::IconLg)
                        .new_tab(true),
                )
                .link(
                    PaginationLink::new("3", "#page-3")
                        .accessible_name("Unavailable page")
                        .disabled(true),
                )
                .ellipsis(),
        );
        assert_eq!(attribute(&tree, root, "role"), Some("navigation"));
        assert_eq!(
            attribute(&tree, root, "aria-label"),
            Some("Search results pages")
        );
        let [current, disabled, ellipsis] = entries(&tree, root)[..] else {
            panic!("expected three entries")
        };
        assert_eq!(attribute(&tree, current, "aria-current"), Some("page"));
        assert_eq!(
            tree.presentation::<IntrinsicWidth>(current),
            Some(&IntrinsicWidth(36))
        );
        let link = tree.binding::<Link>(current).unwrap();
        assert_eq!(link.href, "#page-2");
        assert!(link.new_tab);
        assert!(tree.binding::<Link>(disabled).is_none());
        assert_eq!(
            attribute(&tree, disabled, "aria-label"),
            Some("Unavailable page")
        );
        assert_eq!(attribute(&tree, disabled, "aria-disabled"), Some("true"));
        assert!(tree.binding::<Link>(ellipsis).is_none());
        assert_eq!(attribute(&tree, ellipsis, "aria-hidden"), Some("true"));
        assert!(matches!(
            tree.get(tree.get(ellipsis).unwrap().children[0])
                .unwrap()
                .kind,
            NodeKind::Icon(_)
        ));
    }

    #[test]
    fn responsive_labels_keep_link_names_and_chevrons_follow_rtl() {
        let (tree, root) = mount(
            PaginationLinks::new()
                .direction(Direction::Rtl)
                .previous("#prev", "السابق")
                .next("#next", "التالي")
                .inline(),
        );
        let [previous, next] = entries(&tree, root)[..] else {
            panic!("expected two links")
        };
        for (link, icon_index, fallback, destination, name) in [
            (previous, 0, '›', "#prev", "Go to previous page"),
            (next, 1, '‹', "#next", "Go to next page"),
        ] {
            let children = &tree.get(link).unwrap().children;
            let NodeKind::Icon(icon) = &tree.get(children[icon_index]).unwrap().kind else {
                panic!("missing chevron")
            };
            assert_eq!(icon.fallback, fallback);
            let style = FollowChildVisibility::source(&tree, children[1 - icon_index]).unwrap();
            assert!(style.at_viewport(639.).hidden);
            assert!(!style.at_viewport(640.).hidden);
            let data = tree.binding::<Link>(link).unwrap();
            assert_eq!(data.href, destination);
            assert_eq!(data.name, name);
            let padding = tree.presentation::<InlinePadding>(link).unwrap();
            assert_eq!(icon.size + padding.start + padding.end, 34);
            assert_eq!(padding.start < padding.end, icon_index == 0);
        }
        assert!(!tree.presentation::<ViewGeometry>(root).unwrap().full_width);
    }
}
