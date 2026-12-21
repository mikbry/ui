use super::*;
use crate::{
    components::{IconStatus, Mikui, Textarea, TextureHandle, View},
    headless::link::Link,
};
use mikui_layout::{compute_layout, LeafMeasure, Measured, Size};
use mikui_runtime::{AccessRole, ButtonVariant, ResolvedStyle};
use mikui_style::element::{HoverFill, Paint, Surface};

fn attribute<'a>(tree: &'a AppTree, node: NodeId, key: &str) -> Option<&'a str> {
    tree.presentation::<ElementAttributes>(node)?
        .0
        .iter()
        .find_map(|(name, value)| (*name == key).then_some(value.as_str()))
}

fn root_item(tree: &AppTree) -> NodeId {
    tree.get(tree.root()).unwrap().children[0]
}

#[test]
fn item_size_can_still_be_matched_exhaustively() {
    let label = |size| match size {
        ItemSize::Default => "default",
        ItemSize::Sm => "sm",
    };
    for size in [ItemSize::Default, ItemSize::Sm] {
        let app = Mikui::new().child(Item::new("Row").extra_small().size(size));
        let tree = app.tree();
        assert_eq!(
            attribute(tree, root_item(tree), "data-size"),
            Some(label(size))
        );
    }
}

#[test]
fn vector_media_and_secondary_text_are_ordinary_named_parts() {
    let app = Mikui::new().child(
        Item::new("Song")
            .title_detail("Album")
            .description("Singer")
            .secondary("3:45")
            .extra_small()
            .compact_description()
            .media_icon(Icon::status(IconStatus::Ok, IconLabel::Decorative))
            .action_icon(Icon::status(IconStatus::Neutral, IconLabel::Decorative))
            .footer("Details"),
    );
    let tree = app.tree();
    let root = root_item(tree);
    let attrs = tree.presentation::<ViewGeometry>(root).unwrap();
    assert_eq!(
        (attrs.padding, attrs.padding_inline, attrs.gap),
        (Some(8), Some(10), Some(8))
    );
    assert_eq!(attribute(tree, root, "data-size"), Some("xs"));
    let by_slot = |slot| {
        tree.nodes()
            .find(|node| attribute(tree, node.id, "data-slot") == Some(slot))
            .unwrap()
    };
    let media = by_slot("item-media");
    assert_eq!(attribute(tree, media.id, "data-variant"), Some("icon"));
    assert_eq!(attribute(tree, media.id, "aria-hidden"), Some("true"));
    assert!(
        matches!(&tree.get(media.children[0]).unwrap().kind, NodeKind::Icon(icon) if icon.size == 16)
    );
    let title = by_slot("item-title");
    assert_eq!(title.children.len(), 2);
    assert!(tree.presentation::<BlockText>(title.children[0]).is_some());
    let actions = by_slot("item-actions");
    assert!(matches!(
        &tree.get(actions.children[0]).unwrap().kind,
        NodeKind::Icon(_)
    ));
    for (slot, content) in [("item-description", "3:45"), ("item-footer", "Details")] {
        assert!(tree
            .nodes()
            .any(|node| attribute(tree, node.id, "data-slot") == Some(slot)
                && matches!(&node.kind, NodeKind::Text(text) if text.content == content)));
    }
    assert!(tree
        .nodes()
        .all(|node| !matches!(node.kind, NodeKind::Custom { .. })));
}

#[test]
fn passive_rows_become_links_and_nested_controls_keep_their_own_actions() {
    let app = Mikui::new().child(
        ItemGroup::new()
            .separated(false)
            .item(
                Item::new("Documentation")
                    .variant(ItemVariant::Outline)
                    .link_in_new_tab("#documentation"),
            )
            .item(
                Item::new("Accessories")
                    .link("#accessories")
                    .media_component(View::new().child(Button::new("Open").on_press(|| {}))),
            )
            .item(
                Item::new("Disabled editor")
                    .link("#disabled")
                    .media_component(Textarea::new("").disabled(true)),
            )
            .item(Item::new("Plain")),
    );
    let tree = app.tree();
    let group = root_item(tree);
    let [linked, button_row, disabled_row, plain] = tree.get(group).unwrap().children[..] else {
        panic!("expected four rows")
    };
    assert_eq!(attribute(tree, group, "role"), Some("list"));
    for wrapper in [linked, button_row, disabled_row] {
        assert_eq!(attribute(tree, wrapper, "role"), Some("listitem"));
        assert!(tree.presentation::<Passive>(wrapper).is_some());
        assert!(tree.binding::<Link>(wrapper).is_none());
    }
    let inner = |id| tree.get(id).unwrap().children[0];
    let link = inner(linked);
    let item = inner(button_row);
    let disabled = inner(disabled_row);
    assert_eq!(attribute(tree, link, "role"), None);
    assert_eq!(attribute(tree, link, "data-slot"), Some("item"));
    assert_eq!(attribute(tree, plain, "role"), Some("listitem"));
    assert_eq!(attribute(tree, plain, "data-slot"), Some("item"));
    assert_eq!(
        tree.binding::<Link>(link),
        Some(&Link {
            name: "Documentation".into(),
            href: "#documentation".into(),
            new_tab: true
        })
    );
    let semantics = mikui_runtime::tree_access_semantics(tree, tree.get(link).unwrap());
    assert_eq!(semantics.role, AccessRole::Link);
    assert!(semantics.focusable);
    assert_eq!(
        tree.presentation::<HoverFill>(link),
        Some(&HoverFill(Paint::Muted))
    );
    assert_eq!(
        tree.presentation::<Surface>(link).unwrap().stroke,
        Some((Paint::Border, 1.0))
    );
    assert!(tree.presentation::<Passive>(link).is_none());
    assert!(tree.binding::<Link>(item).is_none());
    assert!(tree.binding::<Link>(disabled).is_none());
    let button = tree
        .nodes()
        .find(|node| matches!(&node.kind, NodeKind::Button(props) if props.on_press.is_some()))
        .unwrap();
    assert!(tree.presentation::<Passive>(button.id).is_none());
}

#[test]
fn hidden_link_wrappers_do_not_take_column_space_and_both_descriptions_clamp() {
    use mikui_style::element::LineClamp;
    let mut app = Mikui::new().child(
        ItemGroup::new()
            .columns(2)
            .item(
                Item::new("Visible")
                    .description("Primary")
                    .secondary("Secondary"),
            )
            .item(Item::new("Hidden").link("#hidden").class("hidden")),
    );
    let tree = app.tree();
    let row = tree.get(root_item(tree)).unwrap().children[0];
    let [visible, hidden] = tree.get(row).unwrap().children[..] else {
        panic!()
    };
    let link = tree.get(hidden).unwrap().children[0];
    let layout = compute_layout(tree, Size::new(320., 320.), &FixtureMeasure);
    assert_eq!(
        layout.get(visible).unwrap().size.width,
        layout.get(row).unwrap().size.width
    );
    let limits = tree
        .nodes()
        .filter(|node| attribute(tree, node.id, "data-slot") == Some("item-description"))
        .map(|node| tree.presentation::<LineClamp>(node.id).unwrap().0.get())
        .collect::<Vec<_>>();
    assert_eq!(limits, [2, 2]);

    let tree = app.tree_mut();
    for (class, width, shown) in [
        ("hidden sm:block", 320., false),
        ("hidden sm:block", 800., true),
        ("sm:hidden", 800., false),
        ("sm:hidden", 320., true),
        ("hidden", 800., false),
        ("", 800., true),
    ] {
        tree.set_class(link, class).unwrap();
        let layout = compute_layout(tree, Size::new(width, 320.), &FixtureMeasure);
        assert_eq!(layout.get(hidden).is_some(), shown);
        assert_eq!(layout.get(link).is_some(), shown);
        let full = layout.get(row).unwrap().size.width;
        let visible_width = layout.get(visible).unwrap().size.width;
        if shown {
            assert_eq!(visible_width, layout.get(hidden).unwrap().size.width);
            assert!(visible_width <= full / 2.);
        } else {
            assert_eq!(visible_width, full);
        }
    }
}

#[test]
fn three_equal_columns_keep_square_header_images_at_narrow_and_wide_widths() {
    let cover = |title| {
        Item::new(title).header_image(Image::from_texture(TextureHandle(1), 128, 64).alt(title))
    };
    let app = Mikui::new().child(
        ItemGroup::new()
            .columns(3)
            .width(ItemWidth::Xl)
            .spacing(ItemSpacing::Md)
            .item(cover("First").link("#first"))
            .item(cover("Second").link("#second"))
            .item(cover("Third").link("#third")),
    );
    let tree = app.tree();
    let group = root_item(tree);
    let row = tree.get(group).unwrap().children[0];
    let items = &tree.get(row).unwrap().children;
    assert_eq!(items.len(), 3);
    assert_eq!(attribute(tree, row, "role"), Some("presentation"));
    let layout = |width| compute_layout(tree, Size::new(width, 320.0), &FixtureMeasure);
    for (available, group_width) in [(320.0, 320.0), (840.0, 576.0)] {
        let layout = layout(available);
        assert_eq!(layout.get(group).unwrap().size.width, group_width);
        let width = (group_width - 32.0) / 3.0;
        let left = layout.get(row).unwrap().origin.x;
        for (index, &wrapper) in items.iter().enumerate() {
            assert_eq!(attribute(tree, wrapper, "role"), Some("listitem"));
            let id = tree.get(wrapper).unwrap().children[0];
            assert!(tree.binding::<Link>(id).is_some());
            let item = layout.get(id).unwrap();
            assert_eq!(layout.get(wrapper), Some(item));
            assert!((item.size.width - width).abs() < 0.001);
            assert!((item.origin.x - (left + index as f32 * (width + 16.0))).abs() < 0.001);
            let header = tree.get(id).unwrap().children[0];
            assert_eq!(attribute(tree, header, "data-slot"), Some("item-header"));
            let frame = tree.get(header).unwrap().children[0];
            let image = tree.get(frame).unwrap().children[0];
            let cover = layout.get(image).unwrap();
            assert!((cover.size.width - cover.size.height).abs() < 0.001);
            assert!((cover.size.width - (width - 26.0)).abs() < 0.001);
        }
    }
}

struct FixtureMeasure;

impl LeafMeasure for FixtureMeasure {
    fn measure_text(
        &self,
        value: &str,
        _: TextVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(value.len() as f32 * 8.0, 20.0)
    }

    fn measure_button(
        &self,
        _: &str,
        _: ButtonVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::default()
    }

    fn measure_text_field(&self, _: &str, _: &str, _: &ResolvedStyle, _: Option<f32>) -> Measured {
        Measured::default()
    }
}
