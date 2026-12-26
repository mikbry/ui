//! The width a View takes as its content, with space that differs by window width.
use mikui_layout::{compute_layout, measure_fixed_width, LeafMeasure, Measured, Size};
use mikui_runtime::view_geometry::{Spacing, SpacingAt};
use mikui_runtime::{AppTree, ButtonVariant, NodeId, ResolvedStyle, TextVariant};

/// Text is 8 wide a character and 20 high.
struct Fixed;

impl LeafMeasure for Fixed {
    fn measure_text(
        &self,
        content: &str,
        _: TextVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(content.chars().count() as f32 * 8.0, 20.0)
    }
    fn measure_button(
        &self,
        label: &str,
        _: ButtonVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(label.chars().count() as f32 * 8.0, 32.0)
    }
    fn measure_text_field(&self, _: &str, _: &str, _: &ResolvedStyle, _: Option<f32>) -> Measured {
        Measured::new(100.0, 32.0)
    }
}

/// Ten characters, 80 wide.
const TEXT: &str = "ten chars!";

fn spacing(narrow: f32, wide: f32) -> Spacing {
    let at = |inline| SpacingAt {
        inline,
        ..Default::default()
    };
    Spacing {
        from: 768.0,
        narrow: at(narrow),
        wide: at(wide),
    }
}

/// A View as wide as its content, with one text.
fn fitting(class: &str, inline: Option<[f32; 2]>) -> (AppTree, NodeId, NodeId) {
    let mut tree = AppTree::new();
    let outer = tree
        .push_view(tree.root(), "flex flex-col items-center")
        .unwrap();
    let view = tree.push_view(outer, class).unwrap();
    if let Some([narrow, wide]) = inline {
        tree.set_presentation(view, spacing(narrow, wide));
    }
    let text = tree.push_text(view, TEXT, TextVariant::Body, "").unwrap();
    (tree, view, text)
}

/// The text's inset in the View, the View's laid out width and its natural one.
fn widths(class: &str, inline: Option<[f32; 2]>, window: f32) -> [f32; 3] {
    let (tree, view, text) = fitting(class, inline);
    let layout = compute_layout(&tree, Size::new(window, 600.0), &Fixed);
    let (view_rect, text_rect) = (layout.get(view).unwrap(), layout.get(text).unwrap());
    [
        text_rect.origin.x - view_rect.origin.x,
        view_rect.size.width,
        measure_fixed_width(&tree, &Fixed, window, view),
    ]
}

#[test]
fn a_fitting_view_below_the_spacings_width_takes_the_narrow_inset() {
    let found = widths("flex flex-col", Some([8.0, 24.0]), 767.0);
    assert_eq!(found, [8.0, 96.0, 96.0]);
}

#[test]
fn a_fitting_view_takes_the_larger_wide_inset() {
    let [inset, width, natural] = widths("flex flex-col", Some([8.0, 24.0]), 768.0);
    assert_eq!(inset, 24.0, "the wide inset places the text");
    assert_eq!([width, natural], [128.0, 128.0], "80 of text and 24 a side");
}

#[test]
fn a_fitting_view_takes_the_smaller_wide_inset() {
    let [inset, width, natural] = widths("flex flex-col", Some([24.0, 8.0]), 768.0);
    assert_eq!(inset, 8.0, "the wide inset places the text");
    assert_eq!([width, natural], [96.0, 96.0], "80 of text and 8 a side");
}

#[test]
fn a_row_gives_a_child_the_width_of_its_wide_inset() {
    let mut tree = AppTree::new();
    let row = tree.push_view(tree.root(), "flex flex-row").unwrap();
    let view = tree.push_view(row, "flex flex-col").unwrap();
    tree.set_presentation(view, spacing(0.0, 24.0));
    tree.push_text(view, TEXT, TextVariant::Body, "").unwrap();
    let next = tree.push_text(row, "next", TextVariant::Body, "").unwrap();
    let layout = compute_layout(&tree, Size::new(800.0, 600.0), &Fixed);
    assert_eq!(layout.get(view).unwrap().size.width, 128.0);
    assert_eq!(layout.get(next).unwrap().origin.x, 128.0);
}

/// Padding classes have no `sm:` or `md:` form in this engine: layout and
/// natural width both use the class without a variant, at every width.
#[test]
fn a_padding_class_with_a_variant_is_read_alike_by_layout_and_natural_width() {
    for window in [639.0, 640.0, 767.0, 768.0] {
        let found = widths("flex flex-col p-2 sm:p-4 md:p-6", None, window);
        assert_eq!(found, [8.0, 96.0, 96.0], "window {window}");
    }
}
