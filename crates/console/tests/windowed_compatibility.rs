use std::{num::NonZeroU32, ops::Range, rc::Rc};

use mikui_console::components::{materialize_windowed_page, ScrollWindow};
use mikui_runtime::{AppTree, ClassParseError, NodeId, WindowedRows};

#[test]
fn owned_tree_supports_the_original_windowed_signatures() {
    let sync: fn(&mut AppTree, NodeId, Range<usize>) -> Result<(), ClassParseError> =
        AppTree::sync_windowed_rows;
    let page: fn(&mut AppTree, &ScrollWindow<'_>) -> Result<(), ClassParseError> =
        materialize_windowed_page;

    let mut tree = AppTree::new();
    let area = tree.push_scroll_area(tree.root(), "").unwrap();
    let rows = WindowedRows {
        count: 10,
        row_height: NonZeroU32::MIN,
    };
    let live = Rc::new(());
    let captures = Rc::downgrade(&live);
    assert!(
        tree.install_windowed_rows(area, rows, move |tree, _, index| {
            if index == 5 {
                return Err(ClassParseError::UnknownToken("bad row".into()));
            }
            let capture = captures.upgrade().unwrap();
            tree.actions_mut().register_local(move |_| {
                let _ = &capture;
            });
            Ok(())
        })
    );

    sync(&mut tree, area, 1..3).unwrap();
    let overlap = tree.mounted_windowed_rows(area)[1];
    let scroll = ScrollWindow {
        page: 1,
        page_lines: 2,
        ..Default::default()
    };
    page(&mut tree, &scroll).unwrap();
    let mounted = tree.mounted_windowed_rows(area).to_vec();
    assert_eq!(mounted[0], overlap);
    assert_eq!(mounted[1].0, 3);
    assert!(page(&mut tree, &ScrollWindow { page: 2, ..scroll }).is_err());
    assert_eq!(tree.mounted_windowed_rows(area), mounted);
    assert_eq!(Rc::strong_count(&live), 3);

    let mut inspected = 0;
    let found = tree.find_windowed_focus_row(area, 4..10, true, |_, _| {
        assert_eq!(Rc::strong_count(&live), 4);
        inspected += 1;
        inspected == 2
    });
    assert_eq!(found, Some(8));
    assert_eq!(Rc::strong_count(&live), 3);
    assert_eq!(tree.mounted_windowed_rows(area), mounted);
}
