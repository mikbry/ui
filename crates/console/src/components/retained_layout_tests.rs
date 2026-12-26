use super::*;
use mikui_runtime::{view_geometry::ShownAt, ButtonVariant};

/// The same Button, shown to a terminal and then not: its row goes with it.
#[test]
fn a_row_that_is_no_longer_shown_is_not_kept_from_the_cache() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let button = tree
        .push_button(root, "Close", ButtonVariant::Primary, "", None)
        .unwrap();
    let mut cache = RetainedLayout::default();
    let shown = |wide: bool| ShownAt {
        from: 768.,
        narrow: !wide,
        wide,
    };
    for wide in [true, false, true] {
        tree.set_presentation(button, shown(wide));
        let (_, selectables, _) = cache.build(&tree, (80, 24)).unwrap();
        assert_eq!(selectables.len(), usize::from(wide), "shown: {wide}");
    }
}
