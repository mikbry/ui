//! `w-full` and `w-a/b` on an image, as a share of the width around it.

use mikui_runtime::{
    AppTree, AspectRatioValue, Direction, ImageFit, ImageSource, NodeId, NodeKind, ResolvedStyle,
    TextVariant, TextureHandle,
};

use super::authored_widths_tests::{view, Boxes};
use super::*;

/// An image 120 px wide and 80 high.
fn image(tree: &mut AppTree, parent: NodeId, class: &str) -> NodeId {
    tree.push_image(
        parent,
        ImageSource::Texture(TextureHandle(1)),
        ImageFit::Cover,
        120,
        80,
        class,
    )
    .unwrap()
}

/// The x, width and height of one image in a `parent` of these classes.
fn placed(parent: &str, class: &str) -> (f32, f32, f32) {
    let mut tree = AppTree::new();
    let root = tree.root();
    let parent = view(&mut tree, root, parent);
    let id = image(&mut tree, parent, class);
    boxes(&tree, &[id])[0]
}

fn boxes(tree: &AppTree, ids: &[NodeId]) -> Vec<(f32, f32, f32)> {
    let layout = compute_layout(tree, Size::new(800.0, 600.0), &Boxes);
    ids.iter()
        .map(|&id| {
            let rect = layout.get(id).unwrap();
            (rect.origin.x, rect.size.width, rect.size.height)
        })
        .collect()
}

#[test]
fn a_share_is_of_the_column_or_row_around_the_image() {
    for parent in [
        "flex flex-col w-80",
        "flex flex-col w-80 items-start",
        "flex w-80",
    ] {
        for (class, width) in [
            ("w-full", 320.0),
            ("w-1/2", 160.0),
            ("w-full max-w-50", 200.0),
            ("w-full max-w-100", 320.0),
            ("w-1/2 max-w-20", 80.0),
            ("", 120.0),
        ] {
            assert_eq!(
                placed(parent, class),
                (0.0, width, 80.0),
                "{parent} {class}"
            );
        }
    }
    let centred = placed("flex flex-col w-80 items-center", "w-1/2");
    assert_eq!(centred, (80.0, 160.0, 80.0));
}

#[test]
fn a_full_width_image_starts_at_the_edge_right_to_left() {
    for parent in ["flex flex-col w-80", "flex w-80"] {
        for (class, x, width) in [("w-full", 0.0, 320.0), ("w-1/2", 160.0, 160.0)] {
            let mut tree = AppTree::new();
            let root = tree.root();
            let parent = view(&mut tree, root, parent);
            tree.set_direction(parent, Some(Direction::Rtl));
            let id = image(&mut tree, parent, class);
            assert_eq!(boxes(&tree, &[id]), [(x, width, 80.0)], "{class}");
        }
    }
}

#[test]
fn a_row_shrinks_a_shared_image_no_further_than_natural_or_share() {
    for (class, beside, width) in [
        // Room left over its natural width.
        ("w-full", "w-40", 160.0),
        // The natural width is the floor.
        ("w-full", "w-60", 120.0),
        // A share under the natural width is its own floor.
        ("w-1/4", "w-70", 80.0),
    ] {
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = view(&mut tree, root, "flex w-80");
        let id = image(&mut tree, row, class);
        view(&mut tree, row, &format!("{beside} shrink-0 h-4"));
        assert_eq!(boxes(&tree, &[id])[0].1, width, "{class} {beside}");
    }
}

#[test]
fn a_frame_still_sizes_its_own_image() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let wrapper = view(&mut tree, root, "flex flex-col w-80");
    let frame = view(&mut tree, wrapper, "");
    let NodeKind::View(props) = &mut tree.get_mut(frame).unwrap().kind else {
        unreachable!()
    };
    props.aspect_ratio = AspectRatioValue::new(16, 9);
    let id = image(&mut tree, frame, "w-1/2");
    assert_eq!(boxes(&tree, &[id]), [(0.0, 320.0, 180.0)]);
}

/// Draws the alternative of every image, 56 px wide.
struct Alternative;

impl LeafMeasure for Alternative {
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
        variant: mikui_runtime::ButtonVariant,
        style: &ResolvedStyle,
        width: Option<f32>,
    ) -> Measured {
        Boxes.measure_button(label, variant, style, width)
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

    fn measure_image_alt(&self, _: &str) -> Option<f32> {
        Some(56.0)
    }
}

#[test]
fn alternative_text_keeps_its_own_width() {
    for parent in ["flex flex-col w-80 items-start", "flex w-80"] {
        let mut tree = AppTree::new();
        let root = tree.root();
        let parent = view(&mut tree, root, parent);
        let id = image(&mut tree, parent, "w-full");
        let NodeKind::Image(props) = &mut tree.get_mut(id).unwrap().kind else {
            unreachable!()
        };
        props.alt = Some("A lake".into());
        let layout = compute_layout(&tree, Size::new(800.0, 600.0), &Alternative);
        assert_eq!(layout.get(id).unwrap().size.width, 56.0);
    }
}
