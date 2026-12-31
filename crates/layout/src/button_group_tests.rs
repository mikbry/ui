//! A `ButtonGroup` that holds other groups.

use mikui_runtime::view_geometry::ViewGeometry;
use mikui_runtime::{
    AppTree, ButtonDetails, ButtonSize, ButtonVariant, Direction, NodeId, NodeKind, ResolvedStyle,
    TextVariant,
};

use super::authored_widths_tests::{view, Boxes};
use super::*;

/// A Button labelled "tall" is twice as high as any other.
struct Heights;

impl LeafMeasure for Heights {
    fn measure_text(
        &self,
        content: &str,
        variant: TextVariant,
        style: &ResolvedStyle,
        width: Option<f32>,
    ) -> Measured {
        Boxes.measure_text(content, variant, style, width)
    }

    fn measure_button(
        &self,
        label: &str,
        _: ButtonVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        let height = if label == "tall" { 48.0 } else { 24.0 };
        Measured::new(label.len() as f32 * 8.0 + 32.0, height)
    }

    fn measure_text_field(
        &self,
        value: &str,
        placeholder: &str,
        style: &ResolvedStyle,
        width: Option<f32>,
    ) -> Measured {
        Boxes.measure_text_field(value, placeholder, style, width)
    }

    fn measure_custom(
        &self,
        kind: &str,
        props: &serde_json::Value,
        style: &ResolvedStyle,
        width: Option<f32>,
    ) -> Measured {
        Boxes.measure_custom(kind, props, style, width)
    }
}

fn group(tree: &mut AppTree, parent: NodeId, class: &str) -> NodeId {
    let group = view(tree, parent, class);
    let NodeKind::View(props) = &mut tree.get_mut(group).unwrap().kind else {
        unreachable!()
    };
    props.button_group = Some(String::new());
    group
}

fn button(tree: &mut AppTree, parent: NodeId, label: &str, class: &str) -> NodeId {
    tree.push_button(parent, label, ButtonVariant::Primary, class, None)
        .unwrap()
}

fn spaced(tree: &mut AppTree, group: NodeId) {
    let geometry = ViewGeometry {
        gap: Some(8),
        ..Default::default()
    };
    tree.set_presentation(group, geometry);
}

#[test]
fn inner_groups_are_spaced_and_pass_the_height_on_in_both_directions() {
    for direction in [Direction::Ltr, Direction::Rtl] {
        let mut tree = AppTree::new();
        let top = tree.root();
        let root = view(&mut tree, top, "flex flex-col items-start");
        tree.set_direction(root, Some(direction));
        let outer = group(&mut tree, root, "flex");
        spaced(&mut tree, outer);
        let first = group(&mut tree, outer, "flex");
        let short = button(&mut tree, first, "a", "");
        let second = group(&mut tree, outer, "flex");
        let tall = button(&mut tree, second, "tall", "");
        let next = button(&mut tree, second, "c", "");
        let third = group(&mut tree, outer, "flex flex-col");
        let upright = button(&mut tree, third, "d", "");
        let layout = compute_layout(&tree, Size::new(800.0, 600.0), &Heights);
        let rect = |id| layout.get(id).unwrap();

        for id in [first, second, third, short, tall, next] {
            assert_eq!(
                rect(id).size.height,
                48.0,
                "{direction:?} {id:?} {:?}",
                [first, second, third, short, tall, next].map(|i| (i, rect(i).size.height))
            );
        }
        assert_eq!(rect(upright).size.height, 24.0);
        let mut order = [first, second, third];
        let mut joined = [tall, next];
        if direction == Direction::Rtl {
            order.reverse();
            joined.reverse();
        }
        for pair in order.windows(2) {
            let end = rect(pair[0]).origin.x + rect(pair[0]).size.width;
            assert_eq!(rect(pair[1]).origin.x - end, 8.0, "{direction:?}");
        }
        let [left, right] = joined.map(rect);
        assert_eq!(left.origin.x + left.size.width, right.origin.x);
        assert_eq!(
            rect(outer).size.width,
            [first, second, third]
                .iter()
                .map(|&id| rect(id).size.width)
                .sum::<f32>()
                + 16.0
        );
    }
}

#[test]
fn a_vertical_group_leaves_an_inner_group_its_own_width() {
    for direction in [Direction::Ltr, Direction::Rtl] {
        let mut tree = AppTree::new();
        let top = tree.root();
        let root = view(&mut tree, top, "flex flex-col items-start");
        tree.set_direction(root, Some(direction));
        let outer = group(&mut tree, root, "flex flex-col");
        spaced(&mut tree, outer);
        let direct = button(&mut tree, outer, "a", "");
        let inner = group(&mut tree, outer, "flex");
        button(&mut tree, inner, "bbbbbbbbbb", "");
        button(&mut tree, inner, "c", "");
        let narrow = group(&mut tree, outer, "flex");
        button(&mut tree, narrow, "d", "");
        let layout = compute_layout(&tree, Size::new(800.0, 600.0), &Heights);
        let rect = |id| layout.get(id).unwrap();

        let whole = rect(outer);
        assert_eq!(rect(inner).size.width, whole.size.width);
        assert_eq!(rect(direct).size.width, whole.size.width);
        assert!(rect(narrow).size.width < whole.size.width);
        let start = |r: Rect| match direction {
            Direction::Ltr => r.origin.x - whole.origin.x,
            Direction::Rtl => whole.origin.x + whole.size.width - r.origin.x - r.size.width,
        };
        assert_eq!(start(rect(narrow)), 0.0);
        let below = rect(inner).origin.y + rect(inner).size.height;
        assert_eq!(rect(narrow).origin.y - below, 8.0);
    }
}

#[test]
fn a_button_with_a_size_does_not_follow_a_taller_group() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let row = view(&mut tree, root, "flex");
    let flat = group(&mut tree, row, "flex");
    let sized = button(&mut tree, flat, "a", "");
    let NodeKind::Button(props) = &mut tree.get_mut(sized).unwrap().kind else {
        unreachable!()
    };
    props.details = Some(Box::new(ButtonDetails {
        size: Some(ButtonSize::Xs),
        ..Default::default()
    }));
    let plain = button(&mut tree, flat, "b", "");
    button(&mut tree, row, "tall", "");
    // Nor a taller member of its own group.
    let mixed = group(&mut tree, row, "flex");
    let low = button(&mut tree, mixed, "c", "");
    let high = button(&mut tree, mixed, "tall", "");
    for id in [low, high] {
        let NodeKind::Button(props) = &mut tree.get_mut(id).unwrap().kind else {
            unreachable!()
        };
        props.details = Some(Box::new(ButtonDetails {
            size: Some(ButtonSize::Xs),
            ..Default::default()
        }));
    }
    let layout = compute_layout(&tree, Size::new(800.0, 600.0), &Heights);
    let height = |id| layout.get(id).unwrap().size.height;
    assert_eq!([flat, sized, plain].map(height), [48.0, 24.0, 48.0]);
    assert_eq!([mixed, low, high].map(height), [48.0, 24.0, 48.0]);
}

#[test]
fn a_button_in_a_member_that_is_no_group_takes_the_members_place() {
    for class in ["flex", "flex flex-col"] {
        let mut tree = AppTree::new();
        let top = tree.root();
        let root = view(&mut tree, top, "flex flex-col items-start");
        let outer = group(&mut tree, root, class);
        button(&mut tree, outer, "a longer label", "");
        let tall = button(&mut tree, outer, "tall", "");
        let wrapper = view(&mut tree, outer, "flex flex-col items-center");
        let inner = button(&mut tree, wrapper, "b", "");
        let layout = compute_layout(&tree, Size::new(600.0, 400.0), &Heights);
        let rect = |id| layout.get(id).unwrap();
        assert_eq!(rect(inner), rect(wrapper), "{class}");
        if class != "flex" {
            assert!(rect(outer).size.width < 600.0, "the wrapper sets no width");
        }
        if class == "flex" {
            assert_eq!(rect(inner).size.height, rect(tall).size.height);
        } else {
            assert_eq!(rect(inner).size.width, rect(tall).size.width);
        }
    }
}
